use std::cell::{Cell, RefCell};
use std::rc::Rc;

use mikui_console::ConsoleResizable;
use mikui_core::components::{Button, Checkbox, Component, Empty, LowerToTree, Mikui, View};
use mikui_core::headless::{PanelLimits, Resizable, ResizableOrientation};
use mikui_runtime::{ClassParseError, NodeKind};

struct Unsupported;
impl Component for Unsupported {}

struct Probe(Rc<RefCell<Mikui>>, Rc<Cell<usize>>);

impl Drop for Probe {
    fn drop(&mut self) {
        let core = self.0.borrow();
        assert_eq!(core.children_len(), 1);
        assert_eq!(core.tree().actions().len(), 1);
        self.1.set(self.1.get() + 1);
    }
}

fn check_split(build: impl FnOnce(Resizable, Probe) -> ConsoleResizable) {
    let calls = Rc::new(Cell::new(0));
    let pressed = calls.clone();
    let core =
        Mikui::new().child(Button::new("Keep").on_press(move || pressed.set(pressed.get() + 1)));
    let registry = core.registry().clone();
    let root = core.tree().root();
    let existing = core.tree().get(root).unwrap().children[0];
    let NodeKind::Button(button) = &core.tree().get(existing).unwrap().kind else {
        unreachable!()
    };
    let action = button.on_press.unwrap();
    let handler = Rc::clone(core.tree().actions().get(action).unwrap());
    let owner = Rc::new(RefCell::new(core));
    let dropped = Rc::new(Cell::new(0));
    let model = Resizable::new(
        ResizableOrientation::Horizontal,
        50.0,
        PanelLimits::default(),
        PanelLimits::default(),
    )
    .unwrap();
    let mut split = build(model, Probe(owner.clone(), dropped.clone()));
    let result = split.lower_to_tree(owner.borrow_mut().tree_mut(), root, &registry);
    assert!(matches!(result, Err(ClassParseError::UnknownToken(_))));
    assert_eq!(dropped.get(), 0);
    drop(split);
    assert_eq!(dropped.get(), 1);
    let core = owner.borrow();
    assert!(Rc::ptr_eq(
        &handler,
        core.tree().actions().get(action).unwrap()
    ));
    core.tree().actions().fire(action);
    assert_eq!(calls.get(), 1);
}

fn button(probe: Probe) -> Button {
    Button::new("Discard").on_press(move || {
        let _keep = &probe;
    })
}

#[test]
fn failed_empty_in_either_pane_keeps_its_payload_alive() {
    let failed = |probe| Empty::new("Pane").media(button(probe)).content(Unsupported);
    check_split(|model, probe| ConsoleResizable::new(model, 3, failed(probe), View::new()));
    check_split(|model, probe| ConsoleResizable::new(model, 3, View::new(), failed(probe)));
    check_split(|model, probe| ConsoleResizable::new(model, 3, Unsupported, button(probe)));
}

#[test]
fn failed_second_pane_rolls_back_first_pane_actions() {
    check_split(|model, probe| ConsoleResizable::new(model, 3, button(probe), Unsupported));
    check_split(|model, probe| {
        ConsoleResizable::new(
            model,
            3,
            Checkbox::new().on_change(move |_| {
                let _keep = &probe;
            }),
            Unsupported,
        )
    });
}
