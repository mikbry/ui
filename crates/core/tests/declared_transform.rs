//! What a component declares on a node's transform reaches the live tree of a
//! view, on the first run and later, and a host's animation is kept (#1410).

mod common;

use std::cell::Cell;
use std::rc::Rc;
use std::time::Duration;

use common::below;
use mikui_core::application::{Application, Cx, EventContext, RunningWindow, Window};
use mikui_core::components::alert::AlertVariant;
use mikui_core::components::view_input::{ViewEvent, ViewInput};
use mikui_core::components::*;
use mikui_core::platform::{PlatformEvent, TestPlatform, TimerToken};
use mikui_runtime::{AppTree, NodeId, NodeKind, Transform};

type Step = Box<dyn FnMut(&mut RunningWindow)>;
type Make = fn(bool) -> View;

/// Run the steps one by one. The views that are due run between two of them.
fn drive(app: Application, steps: Vec<Step>) {
    let total = steps.len();
    let done = Rc::new(Cell::new(0));
    let taken = Rc::clone(&done);
    let mut steps = steps.into_iter();
    app.run_on(&mut TestPlatform::new(), move |mut cx: EventContext<'_>| {
        match cx.event {
            PlatformEvent::Started => {}
            PlatformEvent::Timer(_) => {
                let id = cx.shared.window_ids()[0];
                let window = cx.windows.get_mut(id).expect("open");
                let errors = window.take_errors();
                assert!(errors.is_empty(), "{errors:?}");
                steps.next().expect("a step")(window);
                taken.set(taken.get() + 1);
            }
            _ => return,
        }
        if taken.get() < total {
            cx.platform.set_timer(Duration::ZERO, TimerToken::new(1));
        }
    })
    .expect("run");
    assert_eq!(done.get(), total, "not every step ran");
}

fn built_once(view: View) -> AppTree {
    Mikui::new().child(view).into_parts().0
}

/// The opacity of every node, parents first.
fn opacities(tree: &AppTree) -> Vec<f32> {
    below(tree, tree.root())
        .into_iter()
        .map(|id| tree.get(id).unwrap().transform.opacity)
        .collect()
}

/// A view built with `first`, then three times changed and changed back, must
/// each time give the opacities of the same view built once.
fn follows(make: Make, first: bool) {
    let app = Application::new();
    let off = app.state(first);
    let app = app.window(Window::new().view(move |_| make(off.get())));
    let steps = (0..7)
        .map(|at| {
            let shown = first ^ (at % 2 == 1);
            Box::new(move |window: &mut RunningWindow| {
                assert_eq!(
                    opacities(&window.tree),
                    opacities(&built_once(make(shown))),
                    "step {at}, off: {shown}"
                );
                off.set(!shown);
            }) as Step
        })
        .collect();
    drive(app, steps);
}

/// The comparison means something only if the component dims anything.
fn dims(make: Make, to: f32) {
    let found = opacities(&built_once(make(true)));
    assert!(found.contains(&to), "{found:?} has no {to}");
}

fn check(make: Make, to: f32) {
    dims(make, to);
    follows(make, true);
    follows(make, false);
}

fn field_opacity() -> f32 {
    mikui_style::field::field().disabled_opacity
}

fn field(off: bool) -> View {
    View::new().child(Field::new("Name", TextField::new("")).disabled(off))
}

#[test]
fn a_field_dims_its_label_in_a_view() {
    check(field, field_opacity());
}

#[test]
fn a_field_group_title_dims_in_a_view() {
    let make: Make = |off| {
        let group = FieldGroup::new().title("Alerts");
        View::new().child(FieldSet::new("Account", group).disabled(off))
    };
    check(make, field_opacity());
}

#[test]
fn a_label_dims_in_a_view() {
    let make: Make = |off| View::new().child(Label::new("Name").disabled(off));
    check(make, field_opacity());
}

#[test]
fn an_alert_description_dims_in_a_view() {
    // The description is dimmed whenever there is one, so here `off` adds it.
    let make: Make = |off| {
        let alert = Alert::new("Title").variant(AlertVariant::Destructive);
        View::new().child(if off {
            alert.description("More")
        } else {
            alert
        })
    };
    check(
        make,
        mikui_style::alert::alert("destructive", false, None).description_opacity,
    );
}

#[test]
fn an_input_otp_dims_in_a_view() {
    let make: Make = |off| View::new().child(InputOtp::new(4).grouped(2).disabled(off));
    let recipe = mikui_style::input_otp::input_otp(false);
    check(make, recipe.disabled_opacity);
}

fn progress(off: bool) -> View {
    let slider = Slider::new().disabled(off);
    View::new().child(ControlledProgress::new(Progress::new("Upload"), slider))
}

/// The slider with a rail of elements, which a controlled progress composes.
#[test]
fn a_slider_rail_dims_in_a_view() {
    check(progress, mikui_style::slider::DISABLED_OPACITY);
}

#[test]
fn a_range_slider_dims_in_a_view() {
    let make: Make = |off| View::new().child(RangeSlider::new("Price", [0.2, 0.8]).disabled(off));
    check(make, mikui_style::slider::DISABLED_OPACITY);
}

fn pagination(off: bool) -> View {
    let link = PaginationLink::new("1", "/1").disabled(off);
    View::new().child(PaginationLinks::new().link(link))
}

#[test]
fn a_pagination_link_dims_in_a_view() {
    check(
        pagination,
        mikui_style::pagination::link("icon", false, false).disabled_opacity,
    );
}

fn text_node(tree: &AppTree, wanted: &str) -> NodeId {
    below(tree, tree.root())
        .into_iter()
        .find(|&id| {
            matches!(&tree.get(id).unwrap().kind, NodeKind::Text(text) if text.content == wanted)
        })
        .expect("the text")
}

#[test]
fn a_hosts_animation_runs_on_while_the_declaration_changes() {
    let app = Application::new();
    let off = app.state(false);
    let app = app.window(Window::new().view(move |_| field(off.get())));
    let animated = Transform {
        rotation: 0.25,
        scale: 2.0,
        opacity: 0.8,
    };
    let checked = move |window: &mut RunningWindow, disabled: bool| {
        let tree = &window.tree;
        let label = text_node(tree, "Name");
        let declared = if disabled { field_opacity() } else { 1.0 };
        assert_eq!(tree.animated_transform(label), Some(animated));
        assert_eq!(
            tree.get(label).unwrap().transform,
            Transform {
                opacity: animated.opacity * declared,
                ..animated
            }
        );
    };
    drive(
        app,
        vec![
            Box::new(move |window: &mut RunningWindow| {
                let label = text_node(&window.tree, "Name");
                window.tree.set_rotation(label, animated.rotation);
                window.tree.set_scale(label, animated.scale);
                window.tree.set_opacity(label, animated.opacity);
                off.set(true);
            }),
            Box::new(move |window| {
                checked(window, true);
                off.set(false);
            }),
            Box::new(move |window| {
                checked(window, false);
                off.set(true);
            }),
            Box::new(move |window| checked(window, true)),
        ],
    );
}

/// Two of the components declare again on the live tree after an event.
#[test]
fn an_event_on_the_live_tree_leaves_the_declaration_to_the_next_run() {
    let app = Application::new();
    let off = app.state(false);
    let make = |off: bool| {
        View::new()
            .child(InputOtp::new(4).grouped(2).disabled(off))
            .child(ControlledProgress::new(
                Progress::new("Upload"),
                Slider::new().disabled(off),
            ))
    };
    let app = app.window(Window::new().view(move |_| make(off.get())));
    // A focus of the code's editor and a key on the slider's thumb.
    let use_both = |tree: &mut AppTree| {
        let nodes = below(tree, tree.root());
        for &id in &nodes {
            if matches!(tree.get(id).unwrap().kind, NodeKind::TextField(_)) {
                tree.focus_text_field(id);
            }
        }
        for &id in &nodes {
            ViewUpdate::refresh(tree, id);
            let Some(input) = tree.binding::<ViewInput>(id) else {
                continue;
            };
            if let Some(&thumb) = input.controls.last() {
                ViewInput::dispatch(tree, id, ViewEvent::Key(thumb, "ArrowRight"), 320.);
            }
        }
    };
    // Every declared opacity, to see that the events left them alone.
    let same = move |window: &mut RunningWindow, shown: bool| {
        assert_eq!(opacities(&window.tree), opacities(&built_once(make(shown))));
    };
    drive(
        app,
        vec![
            Box::new(move |window: &mut RunningWindow| {
                use_both(&mut window.tree);
                off.set(true);
            }),
            Box::new(move |window| {
                same(window, true);
                use_both(&mut window.tree);
                same(window, true);
                off.set(false);
            }),
            Box::new(move |window| {
                same(window, false);
                use_both(&mut window.tree);
                same(window, false);
                off.set(true);
            }),
            Box::new(move |window| same(window, true)),
        ],
    );
}

/// A keyed component with a disabled Field, run again for a change of its own
/// while it stands inside `around`. `runs` is how often the view itself ran by
/// then: a container that changes what is inside it cannot leave a component to
/// run alone, so the whole view runs.
fn a_component_runs_again(around: fn(Box<dyn FnOnce(View) -> View>) -> View, runs: [u32; 3]) {
    let app = Application::new();
    let name = app.state(0u8);
    let off = app.state(true);
    let count = Rc::new(Cell::new(0));
    let outer = Rc::clone(&count);
    let app = app.window(Window::new().view(move |cx: Cx| {
        outer.set(outer.get() + 1);
        let inner = cx.component("name", move |_| {
            Field::new(format!("Name {}", name.get()), TextField::new("")).disabled(off.get())
        });
        around(Box::new(move |view| view.child(inner)))
    }));
    let whole = move |name: u8, off: bool| {
        let field = Field::new(format!("Name {name}"), TextField::new("")).disabled(off);
        built_once(around(Box::new(move |view| view.child(field))))
    };
    let checked = move |window: &mut RunningWindow, step: usize, name: u8, off: bool| {
        assert_eq!(count.get(), runs[step], "runs of the view");
        assert_eq!(opacities(&window.tree), opacities(&whole(name, off)));
    };
    let (first, second, third) = (checked.clone(), checked.clone(), checked);
    drive(
        app,
        vec![
            Box::new(move |window: &mut RunningWindow| {
                first(window, 0, 0, true);
                name.set(1);
            }),
            Box::new(move |window| {
                second(window, 1, 1, true);
                off.set(false);
            }),
            Box::new(move |window| third(window, 2, 1, false)),
        ],
    );
}

#[test]
fn a_component_that_runs_alone_keeps_its_disabled_field_dimmed() {
    a_component_runs_again(|child| child(View::new()), [1, 1, 1]);
}

#[test]
fn a_component_inside_a_disabled_field_set_stays_dimmed() {
    a_component_runs_again(
        |child| {
            let group = FieldGroup::new().content(child(View::new()));
            View::new().child(FieldSet::new("Set", group).disabled(true))
        },
        [1, 2, 3],
    );
}
