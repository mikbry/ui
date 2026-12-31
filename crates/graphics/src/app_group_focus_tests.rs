//! The focus of a group of views in a native window: four members, the second
//! disabled, between two buttons. Keys and the pointer enter as the window of
//! this build delivers them.

use super::WgpuApp;
use crate::platform::{ElementState, KeyCode};
use crate::{Point, WgpuRendererRegistry};
use mikui_core::components::{
    view_input::{TabindexFocus, ViewEvent, ViewInput},
    Button, ContextMenu, Mikui, Text, View,
};
use mikui_runtime::{view_geometry::ElementAttributes, AppTree, NodeId};
use std::cell::RefCell;

const DISABLED: usize = 1;

thread_local! {
    static HEARD: RefCell<Vec<String>> = const { RefCell::new(Vec::new()) };
    static KEYS: RefCell<Vec<String>> = const { RefCell::new(Vec::new()) };
}

/// What the view was told and did, since the last call.
fn heard() -> Vec<String> {
    HEARD.take()
}

const NONE: [&str; 0] = [];

fn attributes(member: usize, stop: bool) -> ElementAttributes {
    let mut list = vec![("tabindex", if stop { "0" } else { "-1" }.to_owned())];
    if member == DISABLED {
        list.push(("aria-disabled", "true".to_owned()));
    }
    ElementAttributes(list)
}

fn activated(member: usize) -> usize {
    HEARD.with_borrow_mut(|heard| heard.push(format!("activate {member}")));
    member
}

fn handle(tree: &mut AppTree, root: NodeId, event: ViewEvent<'_>, _: f32) -> bool {
    let Some(mut input) = tree.binding::<ViewInput>(root).cloned() else {
        return false;
    };
    let members = input.interactive.clone();
    let at = |id| members.iter().position(|&member| member == id);
    if let ViewEvent::Key(_, key) = event {
        KEYS.with_borrow_mut(|keys| keys.push(key.to_owned()));
    }
    let next = match event {
        ViewEvent::Key(id, key @ ("ArrowRight" | "ArrowLeft")) => {
            let step = if key == "ArrowRight" { 1 } else { -1 };
            let next = at(id).and_then(|i| i.checked_add_signed(step));
            next.filter(|&i| i < members.len())
        }
        // A key reaches a disabled member, and the view ignores it.
        ViewEvent::Key(id, "Enter" | " ") => at(id).filter(|&i| i != DISABLED).map(activated),
        // A host must send none for a disabled member of a group.
        ViewEvent::Activate(id) => at(id).map(activated),
        ViewEvent::Focus(id) => {
            let member = at(id);
            if let Some(member) = member {
                HEARD.with_borrow_mut(|heard| heard.push(format!("focus {member}")));
            }
            member
        }
        _ => None,
    };
    let Some(next) = next else {
        return false;
    };
    for (member, &id) in members.iter().enumerate() {
        tree.set_presentation(id, attributes(member, member == next));
    }
    input.set_focus(members[next]);
    tree.set_binding(root, input);
    true
}

struct Window {
    app: WgpuApp,
    before: NodeId,
    after: NodeId,
    members: Vec<NodeId>,
}

/// Without `marked` the group is an ordinary one.
fn window(marked: bool) -> Window {
    let mut group = View::new();
    for name in ["Zero", "One", "Two", "Three"] {
        group = group.child(View::new().selectable(true).child(Text::new(name)));
    }
    let mut core = Mikui::new()
        .child(Button::new("Before").on_press(|| {}))
        .child(group)
        .child(Button::new("After").on_press(|| {}))
        .child(ContextMenu::new("Document").item("Copy"));
    let tree = core.tree_mut();
    let top = tree.get(tree.root()).unwrap().children.clone();
    let root = top[1];
    let members = tree.get(root).unwrap().children.clone();
    for (member, &id) in members.iter().enumerate() {
        tree.set_presentation(id, attributes(member, member == 0));
    }
    tree.set_binding(root, ViewInput::group(root, members.clone(), handle));
    if marked {
        tree.set_presentation(root, TabindexFocus);
    }
    let mut app = WgpuApp::with_app_tree(core, WgpuRendererRegistry::with_defaults());
    app.set_surface_size(400, 400, 1.0);
    app.rebuild_scene_from_tree();
    heard();
    KEYS.take();
    Window {
        app,
        before: top[0],
        after: top[2],
        members,
    }
}

const NOWHERE: Point = Point { x: 390., y: 390. };

#[derive(Clone, Copy)]
enum Mouse {
    Left,
    Right,
}

#[cfg(winit_shell)]
fn pointer(app: &mut WgpuApp, at: Point, button: Mouse, state: ElementState) {
    use crate::platform::{DeviceId, MouseButton, PhysicalPosition};
    use winit::event::WindowEvent;
    let device_id = DeviceId::dummy();
    let position = PhysicalPosition::new(f64::from(at.x), f64::from(at.y));
    let button = match button {
        Mouse::Left => MouseButton::Left,
        Mouse::Right => MouseButton::Right,
    };
    for event in [
        WindowEvent::CursorMoved {
            device_id,
            position,
        },
        WindowEvent::MouseInput {
            device_id,
            state,
            button,
        },
    ] {
        app.own_window_event(event, &mut None);
    }
}

#[cfg(not(winit_shell))]
fn pointer(app: &mut WgpuApp, at: Point, button: Mouse, state: ElementState) {
    use mikui_native::appkit::{AppKitInput, AppKitPointerPosition};
    app.dispatch_appkit_pointer(AppKitInput::PointerButton {
        position: AppKitPointerPosition {
            logical: [f64::from(at.x), f64::from(at.y)],
            scale_factor: 1.0,
        },
        button: match button {
            Mouse::Left => 0,
            Mouse::Right => 1,
        },
        pressed: state == ElementState::Pressed,
    });
    app.rebuild_scene_from_tree();
}

impl Window {
    fn down(&mut self, at: Point) {
        pointer(&mut self.app, at, Mouse::Left, ElementState::Pressed);
    }

    fn up(&mut self, at: Point) {
        pointer(&mut self.app, at, Mouse::Left, ElementState::Released);
    }

    fn click(&mut self, at: Point) {
        self.down(at);
        self.up(at);
    }

    fn right(&mut self, at: Point) {
        pointer(&mut self.app, at, Mouse::Right, ElementState::Pressed);
        pointer(&mut self.app, at, Mouse::Right, ElementState::Released);
    }

    /// A winit `KeyEvent` cannot be built here: this is what its arm does.
    #[cfg(winit_shell)]
    fn key(&mut self, code: KeyCode, shift: bool) {
        self.app.note_focus_input(None);
        self.app.shift_held = shift;
        if code == KeyCode::Tab {
            self.app.apply_tab_press(shift);
        } else {
            self.app.apply_focused_view_input_key(code.into(), false);
        }
        self.app.shift_held = false;
        self.app.rebuild_scene_from_tree();
    }

    #[cfg(not(winit_shell))]
    fn key(&mut self, code: KeyCode, shift: bool) {
        self.app.appkit_key(code.into(), true, false, shift);
        self.app.appkit_key(code.into(), false, false, shift);
        self.app.rebuild_scene_from_tree();
    }

    fn center(&self, id: NodeId) -> Point {
        let layout = self.app.layouts.iter().find(|l| l.node == id).unwrap();
        layout.rect.center()
    }

    fn member(&self, at: usize) -> Point {
        self.center(self.members[at])
    }

    fn focused(&self) -> Option<NodeId> {
        self.app.focused_node()
    }

    fn ring(&self) -> Option<NodeId> {
        let core = self.app.core().unwrap().borrow();
        self.app.interaction.ring_focus(core.tree())
    }

    /// The focused member and whether it shows the ring.
    fn focus(&self) -> (Option<usize>, bool) {
        let member = self
            .focused()
            .and_then(|id| self.members.iter().position(|&m| m == id));
        (member, member.is_some() && self.ring().is_some())
    }
}

#[test]
fn an_unmarked_group_behaves_as_before() {
    let mut w = window(false);
    let (two, three) = (w.member(2), w.member(3));
    // No focus on the way down, and a release elsewhere drops it.
    w.down(two);
    assert_eq!(w.focused(), None);
    w.up(two);
    assert_eq!(w.focus().0, Some(2));
    assert_eq!(heard(), ["activate 2"]);
    w.down(three);
    assert_eq!(w.focus().0, Some(2));
    w.up(NOWHERE);
    assert_eq!(w.focused(), None);
    assert_eq!(heard(), NONE);
    // A press on the disabled member drops the focus on release.
    w.click(two);
    heard();
    w.down(w.member(DISABLED));
    assert_eq!(w.focus().0, Some(2));
    w.up(w.member(DISABLED));
    assert_eq!(w.focused(), None);
    // A right press on a member moves nothing.
    w.click(two);
    heard();
    w.right(three);
    assert_eq!(w.focus().0, Some(2));
    assert_eq!(heard(), NONE);
    // An arrow does not take the focus to the disabled member.
    w.key(KeyCode::ArrowLeft, false);
    assert_eq!(w.focus().0, Some(2));
    // Tab takes it there, as the stop, and its keys are refused.
    w.click(w.center(w.before));
    w.key(KeyCode::Tab, false);
    w.key(KeyCode::Tab, false);
    assert_eq!(w.focus().0, Some(DISABLED));
    KEYS.take();
    w.key(KeyCode::ArrowRight, false);
    assert_eq!(w.focus().0, Some(DISABLED));
    assert_eq!(KEYS.take(), NONE);
    w.key(KeyCode::Tab, false);
    assert_eq!(w.focused(), Some(w.after));
    w.key(KeyCode::Tab, true);
    assert_eq!(w.focus().0, Some(DISABLED));
    assert_eq!(heard(), NONE);
}

#[test]
fn arrows_and_tab_reach_a_disabled_member_which_does_nothing() {
    let mut w = window(true);
    w.key(KeyCode::Tab, false);
    assert_eq!(w.focused(), Some(w.before));
    w.key(KeyCode::Tab, false);
    assert_eq!(w.focus(), (Some(0), true));
    w.key(KeyCode::ArrowRight, false);
    assert_eq!(w.focus(), (Some(DISABLED), true));
    KEYS.take();
    w.key(KeyCode::Enter, false);
    w.key(KeyCode::Space, false);
    assert_eq!(KEYS.take(), ["Enter", " "]);
    assert_eq!(w.focus(), (Some(DISABLED), true));
    w.key(KeyCode::ArrowRight, false);
    assert_eq!(w.focus(), (Some(2), true));
    w.key(KeyCode::ArrowLeft, false);
    assert_eq!(w.focus(), (Some(DISABLED), true));
    w.key(KeyCode::Tab, false);
    assert_eq!(w.focused(), Some(w.after));
    w.key(KeyCode::Tab, true);
    assert_eq!(w.focus(), (Some(DISABLED), true));
    w.key(KeyCode::Tab, true);
    assert_eq!(w.focused(), Some(w.before));
    assert_eq!(heard(), NONE, "the view's own moves and no activation");
}

#[test]
fn a_shifted_arrow_home_or_end_is_offered_under_its_shifted_name_first() {
    let mut w = window(true);
    w.click(w.member(2));
    KEYS.take();
    for code in [
        KeyCode::ArrowUp,
        KeyCode::ArrowDown,
        KeyCode::ArrowLeft,
        KeyCode::ArrowRight,
        KeyCode::Home,
        KeyCode::End,
    ] {
        w.key(code, true);
        let keys = KEYS.take();
        assert_eq!(keys[0], format!("Shift+{code:?}"), "{keys:?}");
    }
    w.key(KeyCode::Home, false);
    assert_eq!(KEYS.take(), ["Home"]);
}

#[test]
fn tab_onto_a_stop_that_is_not_the_present_member_is_heard() {
    for stop in [2, DISABLED] {
        let mut w = window(true);
        {
            let mut core = w.app.core().unwrap().borrow_mut();
            for (member, &id) in w.members.iter().enumerate() {
                core.tree_mut()
                    .set_presentation(id, attributes(member, member == stop));
            }
        }
        w.app.rebuild_scene_from_tree();
        w.key(KeyCode::Tab, false);
        w.key(KeyCode::Tab, false);
        assert_eq!(w.focus(), (Some(stop), true));
        assert_eq!(heard(), [format!("focus {stop}")]);
        w.key(KeyCode::Tab, false);
        assert_eq!(w.focused(), Some(w.after));
        w.key(KeyCode::Tab, true);
        assert_eq!(w.focus(), (Some(stop), true));
        assert_eq!(heard(), NONE, "it is the present member now");
    }
}

/// The present member is 2 and the stop is 0: a right press on 2 moves neither.
#[test]
fn tab_leaves_a_focused_member_that_is_no_stop_from_its_place() {
    let mut w = window(true);
    let two = w.member(2);
    w.click(two);
    {
        let mut core = w.app.core().unwrap().borrow_mut();
        for (member, &id) in w.members.iter().enumerate() {
            core.tree_mut()
                .set_presentation(id, attributes(member, member == 0));
        }
    }
    w.app.rebuild_scene_from_tree();
    w.right(two);
    w.key(KeyCode::Tab, false);
    assert_eq!(w.focused(), Some(w.after));
    w.right(two);
    w.key(KeyCode::Tab, true);
    assert_eq!(w.focus().0, Some(0));
}

#[test]
fn a_mouse_moves_the_focus_on_the_way_down_and_shows_no_ring() {
    let mut w = window(true);
    let (two, three, off) = (w.member(2), w.member(3), w.member(DISABLED));
    w.down(two);
    assert_eq!(w.focus(), (Some(2), false));
    assert_eq!(heard(), ["focus 2"]);
    w.up(NOWHERE);
    assert_eq!(w.focus(), (Some(2), false));
    assert_eq!(heard(), NONE);
    // Released on another member or another control.
    for elsewhere in [three, w.center(w.after)] {
        w.down(two);
        w.up(elsewhere);
        assert_eq!(w.focus(), (Some(2), false));
        assert_eq!(heard(), NONE);
    }
    w.click(three);
    assert_eq!(w.focus(), (Some(3), false));
    assert_eq!(heard(), ["focus 3", "activate 3"]);
    // The next key shows the ring, an arrow that moves nothing too.
    w.key(KeyCode::ArrowRight, false);
    assert_eq!(w.focus(), (Some(3), true));
    for (code, member, at) in [(KeyCode::Enter, 2, two), (KeyCode::Space, 3, three)] {
        w.click(at);
        assert_eq!(w.focus(), (Some(member), false));
        w.key(code, false);
        assert_eq!(w.focus(), (Some(member), true), "{code:?}");
    }
    heard();
    w.down(off);
    assert_eq!(w.focused(), None);
    w.up(off);
    assert_eq!(w.focused(), None);
    assert_eq!(heard(), NONE);
    // Pressed on the disabled member and released on an enabled one.
    for elsewhere in [three, w.center(w.after)] {
        w.down(off);
        w.up(elsewhere);
        assert_eq!(w.focused(), None);
        assert_eq!(heard(), NONE);
    }
}

#[test]
fn nothing_behind_a_disabled_member_takes_its_press() {
    let mut w = window(true);
    let (off, after) = (w.member(DISABLED), w.after);
    // A control's hit area under the whole window, painted first.
    let mut behind = w
        .app
        .hit_tests
        .iter()
        .find(|hit| hit.node == after)
        .unwrap()
        .clone();
    behind.rect = crate::Rect::new(Point::new(0., 0.), crate::Size::new(400., 400.));
    w.app.hit_tests.insert(0, behind);
    w.app.handle_mouse_press(off, std::time::Instant::now());
    assert_eq!(w.app.pointer.armed(), None);
    assert_eq!(w.focused(), None);
    w.app.handle_mouse_release(off);
    assert_eq!(w.focused(), None);
    assert_eq!(heard(), NONE);
}

/// The text of a member is a control's, also where the group lets text be
/// selected: a drag over it is a press.
#[test]
fn a_drag_over_a_member_selects_no_text() {
    let mut w = window(true);
    for (member, focused) in [(2, Some(2)), (DISABLED, None)] {
        let label = {
            let core = w.app.core().unwrap().borrow();
            core.tree().get(w.members[member]).unwrap().children[0]
        };
        let rect = w.app.layouts.iter().find(|l| l.node == label).unwrap().rect;
        let (start, end) = (rect.origin.x + 1., rect.origin.x + 20.);
        w.down(Point::new(start, rect.center().y));
        w.app.drag_selectable_text(Point::new(end, rect.center().y));
        w.up(Point::new(end, rect.center().y));
        assert_eq!(w.focus().0, focused);
        let core = w.app.core().unwrap().borrow();
        assert!(w.app.interaction.text_selection(core.tree()).is_none());
    }
}

#[test]
fn the_pointer_may_leave_the_window_while_it_holds_a_member() {
    let mut w = window(true);
    w.down(w.member(2));
    w.app.handle_cursor_left();
    w.up(NOWHERE);
    assert_eq!(w.focus(), (Some(2), false));
    assert_eq!(heard(), ["focus 2"]);
    // A release that never arrives leaves nothing for the next one.
    w.down(w.member(3));
    w.app.cancel_window_input();
    heard();
    w.click(w.center(w.before));
    assert_eq!(w.focused(), None);
}

#[test]
fn a_right_press_moves_the_focus_and_activates_nothing() {
    let mut w = window(true);
    let (two, off) = (w.member(2), w.member(DISABLED));
    w.right(two);
    assert_eq!(w.focus(), (Some(2), false));
    assert_eq!(heard(), ["focus 2"]);
    w.right(off);
    assert_eq!(w.focused(), None);
    assert_eq!(heard(), NONE);
}

#[test]
fn a_right_press_still_opens_a_context_menu_and_one_on_a_member_closes_it() {
    let mut w = window(true);
    let trigger = {
        let core = w.app.core().unwrap().borrow();
        let tree = core.tree();
        w.app
            .layouts
            .iter()
            .find(|l| {
                mikui_core::components::context_menu::trigger_for(tree, l.node) == Some(l.node)
            })
            .unwrap()
            .rect
            .center()
    };
    w.right(trigger);
    assert!(w.app.context_popup.is_some());
    assert_eq!(heard(), NONE);
    w.right(w.member(2));
    assert!(w.app.context_popup.is_none());
    assert_eq!(w.focus(), (Some(2), false));
    assert_eq!(heard(), ["focus 2"]);
}

/// A finger reaches the window of winit only.
#[cfg(winit_shell)]
fn finger(w: &mut Window, id: u64, phase: crate::platform::TouchPhase, at: Point) {
    use crate::platform::{DeviceId, PhysicalPosition, Touch};
    use winit::event::WindowEvent;
    let event = WindowEvent::Touch(Touch {
        device_id: DeviceId::dummy(),
        phase,
        location: PhysicalPosition::new(f64::from(at.x), f64::from(at.y)),
        force: None,
        id,
    });
    w.app.own_window_event(event, &mut None);
}

#[cfg(winit_shell)]
#[test]
fn a_tap_focuses_and_activates_and_a_touch_that_moves_away_does_nothing() {
    use crate::platform::TouchPhase::{Cancelled, Ended, Moved, Started};
    let mut w = window(true);
    let (two, three, off) = (w.member(2), w.member(3), w.member(DISABLED));
    finger(&mut w, 1, Started, two);
    assert_eq!(w.focused(), None, "nothing on the way down");
    assert_eq!(heard(), NONE);
    finger(&mut w, 1, Ended, two);
    assert_eq!(w.focus(), (Some(2), false));
    assert_eq!(heard(), ["focus 2", "activate 2"]);
    // With the ring shown, a touch that does nothing leaves it.
    w.key(KeyCode::ArrowRight, false);
    assert_eq!(w.focus(), (Some(3), true));
    for start in [three, off] {
        finger(&mut w, 2, Started, start);
        finger(&mut w, 2, Moved, NOWHERE);
        finger(&mut w, 2, Ended, NOWHERE);
        finger(&mut w, 3, Started, start);
        finger(&mut w, 3, Cancelled, start);
        finger(&mut w, 3, Ended, start);
        assert_eq!(w.focus(), (Some(3), true));
    }
    // A second finger makes it no tap.
    finger(&mut w, 4, Started, two);
    finger(&mut w, 5, Started, three);
    finger(&mut w, 5, Ended, three);
    finger(&mut w, 4, Ended, two);
    assert_eq!(w.focus(), (Some(3), true));
    assert_eq!(heard(), NONE);
    finger(&mut w, 6, Started, off);
    finger(&mut w, 6, Ended, off);
    assert_eq!(w.focused(), None);
    assert_eq!(heard(), NONE);
    // Other controls still take no finger.
    let after = w.center(w.after);
    finger(&mut w, 7, Started, after);
    finger(&mut w, 7, Ended, after);
    assert_eq!(w.focused(), None);
    let mut plain = window(false);
    let two = plain.member(2);
    finger(&mut plain, 1, Started, two);
    finger(&mut plain, 1, Ended, two);
    assert_eq!(plain.focused(), None);
    assert_eq!(heard(), NONE);
}
