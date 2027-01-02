#[path = "complete_tests.rs"]
mod complete;
#[path = "on_screen_tests.rs"]
mod on_screen;

#[cfg(all(target_os = "macos", feature = "appkit-host"))]
#[path = "command_tests.rs"]
mod commands;

use std::cell::RefCell;
use std::rc::Rc;
use std::time::{Duration, Instant};

use mikui_core::components::{
    Button, Dialog, Mikui, Popover, Table, TableCell, TableRow, Text, TextField, View,
};
use mikui_core::text_selection::TextPosition;
use mikui_runtime::{ActionId, NodeKind, TextFieldKind};

use super::*;
use crate::app::PointerCursor;
#[cfg(winit_shell)]
use crate::app::WindowEvent;
use crate::platform::{Key, KeyCode, PhysicalKey};
use crate::types::CornerRadii;
use crate::walker::HitTestEntry;
use crate::{Primitive, WgpuRendererRegistry};

/// A clipboard that only records, so no test touches the computer's.
#[derive(Default)]
struct Clipboard(RefCell<Vec<String>>);

impl mikui_core::platform::PlatformHost for Clipboard {
    fn copy_to_clipboard(&self, text: &str) -> Result<(), mikui_core::error::MikuiError> {
        self.0.borrow_mut().push(text.to_owned());
        Ok(())
    }

    fn share(
        &self,
        _: mikui_core::platform::ShareRequest,
    ) -> Result<(), mikui_core::error::MikuiError> {
        Ok(())
    }
}

struct Window {
    app: WgpuApp,
    actions: Vec<(NodeId, ActionId)>,
    clipboard: Rc<Clipboard>,
    now: Instant,
}

impl std::ops::Deref for Window {
    type Target = WgpuApp;

    fn deref(&self) -> &WgpuApp {
        &self.app
    }
}

impl std::ops::DerefMut for Window {
    fn deref_mut(&mut self) -> &mut WgpuApp {
        &mut self.app
    }
}

fn window(core: Mikui) -> Window {
    let mut app = WgpuApp::with_app_tree(core, WgpuRendererRegistry::with_defaults());
    let clipboard = Rc::new(Clipboard::default());
    app.set_platform_host(clipboard.clone());
    app.rebuild_scene_from_tree();
    Window {
        app,
        actions: Vec::new(),
        clipboard,
        now: Instant::now(),
    }
}

/// A selectable View with these children, one above the other.
fn column() -> View {
    View::new().class("flex flex-col").selectable(true)
}

impl Window {
    fn node(&self, content: &str) -> NodeId {
        let core = self.core.as_ref().unwrap().borrow();
        let id = core
            .tree()
            .nodes()
            .find(|node| match &node.kind {
                NodeKind::Text(text) => text.content == content,
                NodeKind::Button(button) => button.label == content,
                NodeKind::TextField(field) => field.value == content,
                // The trigger of a dialog.
                NodeKind::Custom { props, .. } => props["label"] == content,
                _ => false,
            })
            .unwrap_or_else(|| panic!("no node {content:?}"))
            .id;
        id
    }

    fn rect(&self, node: NodeId) -> crate::Rect {
        self.layouts.iter().find(|l| l.node == node).unwrap().rect
    }

    /// In the line of `content`, `x` pixels from its left edge.
    fn at(&self, content: &str, x: f32) -> Point {
        let rect = self.rect(self.node(content));
        Point::new(rect.origin.x + x, rect.origin.y + rect.size.height / 2.0)
    }

    fn start(&self, content: &str) -> Point {
        self.at(content, 1.0)
    }

    /// Past the last character of a text that is as wide as the window.
    fn end(&self, content: &str) -> Point {
        let width = self.rect(self.node(content)).size.width;
        self.at(content, width - 1.0)
    }

    /// A press, well after any earlier one.
    fn press(&mut self, point: Point) {
        self.now += Duration::from_secs(2);
        self.press_again(point);
    }

    /// A press that can continue a double click.
    fn press_again(&mut self, point: Point) {
        let now = self.now;
        self.press_rows();
        self.at_pointer(point);
        if self.app.handle_mouse_press(point, now) {
            self.app.rebuild_scene_from_tree();
        }
    }

    fn at_pointer(&mut self, point: Point) {
        let scale = f64::from(self.ui_scale);
        self.app
            .pointer
            .update_cursor_raw(f64::from(point.x) * scale, f64::from(point.y) * scale);
    }

    /// The pointer-moved event of the winit shell.
    fn moved(&mut self, point: Point) {
        self.press_rows();
        #[cfg(winit_shell)]
        {
            let scale = f64::from(self.ui_scale);
            let position = crate::platform::PhysicalPosition::new(
                f64::from(point.x) * scale,
                f64::from(point.y) * scale,
            );
            self.app.own_window_event(
                WindowEvent::CursorMoved {
                    device_id: crate::platform::DeviceId::dummy(),
                    position,
                },
                &mut None,
            );
        }
        #[cfg(not(winit_shell))]
        {
            self.at_pointer(point);
            if self.app.drag_selectable_text(point) {
                self.app.rebuild_scene_from_tree();
            }
            self.app.update_hovered_node();
            self.app.update_cursor_icon();
        }
        // A row's hover redraws, which drops the entries added by hand.
        if !self.actions.is_empty() {
            self.press_rows();
            self.app.update_cursor_icon();
        }
    }

    fn release(&mut self, point: Point) {
        self.press_rows();
        self.at_pointer(point);
        if self.app.handle_mouse_release(point) {
            self.app.rebuild_scene_from_tree();
        }
    }

    fn click(&mut self, point: Point) {
        self.press(point);
        self.release(point);
    }

    fn drag(&mut self, from: Point, to: Point) {
        self.press(from);
        self.moved(to);
        self.release(to);
    }

    fn copy(&mut self) -> Option<String> {
        let before = self.clipboard.0.borrow().len();
        self.app.ctrl_held = true;
        let _ = self.app.try_clipboard_shortcut(&Key::Character("c".into()));
        self.app.ctrl_held = false;
        self.clipboard.0.borrow().get(before).cloned()
    }

    fn select_all(&mut self) -> Option<bool> {
        self.host_modifier(true);
        let handled = self.app.try_select_all_text(&Key::Character("a".into()));
        self.host_modifier(false);
        self.app.rebuild_scene_from_tree();
        handled
    }

    fn host_modifier(&mut self, held: bool) {
        if cfg!(target_os = "macos") {
            self.app.cmd_held = held;
        } else {
            self.app.ctrl_held = held;
        }
    }

    fn selected(&self) -> Option<String> {
        let core = self.core.as_ref().unwrap().borrow();
        self.interaction.copied_text(core.tree())
    }

    fn highlights(&self) -> usize {
        let fill = self.theme.tokens.input_selection_fill;
        self.scene
            .primitives
            .iter()
            .filter(|p| matches!(p, Primitive::Quad(quad) if quad.fill == fill))
            .count()
    }

    fn edit_tree(&mut self, change: impl FnOnce(&mut mikui_runtime::AppTree)) {
        let owner = self.core.as_ref().unwrap().clone();
        change(owner.borrow_mut().tree_mut());
        self.app.rebuild_scene_from_tree();
    }
}

fn three() -> Window {
    window(
        Mikui::new().child(
            column()
                .child(Text::new("one two"))
                .child(Text::new("three four"))
                .child(Text::new("five")),
        ),
    )
}

#[test]
fn a_click_selects_nothing_and_a_drag_selects_and_copies() {
    let mut w = three();
    w.click(w.start("one two"));
    let core = w.core.clone().unwrap();
    let selection = w
        .interaction
        .text_selection(core.borrow().tree())
        .cloned()
        .expect("the container of the click");
    assert_eq!(selection.anchor, selection.focus);
    assert_eq!((w.selected(), w.copy(), w.highlights()), (None, None, 0));

    w.press(w.start("one two"));
    assert_eq!(w.highlights(), 0);
    w.moved(w.end("three four"));
    assert_eq!(w.highlights(), 2);
    // Far outside the text, the container and the window.
    w.moved(Point::new(5000.0, 5000.0));
    assert_eq!(w.selected().as_deref(), Some("one two\nthree four\nfive"));
    w.moved(Point::new(-50.0, -50.0));
    assert_eq!(w.selected(), None);
    w.moved(w.end("five"));
    w.release(w.end("five"));
    assert_eq!(w.copy().as_deref(), Some("one two\nthree four\nfive"));
    // Without the button, moving changes nothing.
    w.moved(w.start("one two"));
    assert_eq!(w.selected().as_deref(), Some("one two\nthree four\nfive"));
}

#[test]
fn a_drag_starts_only_past_a_few_pixels() {
    let mut w = three();
    let from = w.start("one two");
    w.press(from);
    w.moved(Point::new(from.x + 4.0, from.y));
    assert!(!w.dragging_text());
    w.moved(Point::new(from.x + 40.0, from.y));
    assert!(w.dragging_text());
}

/// A table whose rows have an action.
fn rows() -> (Window, Rc<std::cell::Cell<usize>>) {
    let row = |name: &str| {
        TableRow::new()
            .cell(TableCell::text(name))
            .cell(TableCell::text("value"))
    };
    let core = Mikui::new()
        .child(column().child(Table::new().row(row("first row")).row(row("second row"))));
    let mut w = window(core);
    let fired = Rc::new(std::cell::Cell::new(0));
    let owner = w.core.as_ref().unwrap().clone();
    let nodes: Vec<NodeId> = {
        let core = owner.borrow();
        let rows = core
            .tree()
            .nodes()
            .filter(|node| matches!(node.kind, NodeKind::TableRow(_)))
            .map(|node| node.id)
            .collect();
        rows
    };
    for node in nodes {
        let count = fired.clone();
        let action = owner
            .borrow_mut()
            .tree_mut()
            .register_node_action(node, move |_| count.set(count.get() + 1))
            .unwrap();
        w.actions.push((node, action));
    }
    w.press_rows();
    (w, fired)
}

impl Window {
    /// A table row has no action of its own to build with, so its hit entry
    /// is added after each walk, under all the others.
    fn press_rows(&mut self) {
        for &(node, action) in &self.actions {
            if self.app.hit_tests.iter().any(|hit| hit.node == node) {
                continue;
            }
            let rect = self
                .app
                .layouts
                .iter()
                .find(|l| l.node == node)
                .unwrap()
                .rect;
            self.app.hit_tests.insert(
                0,
                HitTestEntry {
                    node,
                    rect,
                    action: Some(action),
                    disabled: false,
                    corner_radii: CornerRadii::all(0.0),
                    clip_rect: None,
                    rounded_clip: None,
                    value_rect: None,
                    transform: None,
                },
            );
        }
    }
}

#[test]
fn a_row_with_an_action_acts_on_a_click_and_a_shake_but_not_on_a_drag() {
    let (mut w, fired) = rows();
    let from = w.start("first row");
    w.click(from);
    assert_eq!(fired.get(), 1);

    w.press(from);
    let shaken = Point::new(from.x + 2.0, from.y + 2.0);
    w.moved(shaken);
    w.release(shaken);
    assert_eq!(fired.get(), 2);
    assert_eq!(w.selected(), None);

    w.press(from);
    w.moved(Point::new(from.x + 30.0, from.y));
    assert_eq!(w.armed_node, None);
    assert_eq!(w.interaction.hovered_node, None, "nothing is hovered");
    // Back to where it was pressed: still no click.
    w.moved(Point::new(from.x + 30.0, from.y));
    w.release(from);
    assert_eq!(fired.get(), 2);
}

#[test]
fn the_second_click_of_a_double_click_selects_a_word_and_does_not_act() {
    let (mut w, fired) = rows();
    let at = w.start("first row");
    w.click(at);
    w.press_again(at);
    assert_eq!(w.selected().as_deref(), Some("first"));
    w.release(at);
    assert_eq!(fired.get(), 1);
}

#[test]
fn the_cursor_is_an_i_beam_over_text_unless_the_row_shows_a_pointer() {
    let mut w = three();
    w.moved(w.start("one two"));
    assert_eq!(w.current_cursor, PointerCursor::Text);
    w.moved(Point::new(5.0, 500.0));
    assert_eq!(w.current_cursor, PointerCursor::Default);
    w.press(w.start("one two"));
    w.moved(Point::new(5.0, 500.0));
    assert_eq!(w.current_cursor, PointerCursor::Text, "during a drag");
    w.release(Point::new(5.0, 500.0));

    let (mut w, _) = rows();
    w.moved(w.start("first row"));
    assert_eq!(w.current_cursor, PointerCursor::Pointer);
}

#[test]
fn a_control_never_starts_a_selection_and_clears_the_one_there_is() {
    let fired = Rc::new(std::cell::Cell::new(0));
    let count = fired.clone();
    let mut w = window(
        Mikui::new().child(
            column()
                .child(Text::new("before"))
                .child(Button::new("act").on_press(move || count.set(count.get() + 1)))
                .child(Button::new("go").link("/there"))
                .child(TextField::new("typed"))
                .child(Text::new("after")),
        ),
    );
    for (clicks, control) in ["act", "go", "typed"].into_iter().enumerate() {
        w.select_all_from("before", "after");
        let at = w.start(control);
        let at = Point::new(at.x + 8.0, at.y);
        w.press(at);
        assert_eq!(w.selected(), None, "{control}");
        w.moved(w.end("after"));
        assert!(!w.dragging_text(), "{control}");
        assert_eq!(w.selected(), None, "{control}");
        w.moved(at);
        w.release(at);
        assert_eq!(fired.get(), 1, "{control} {clicks}");
    }
}

impl Window {
    fn select_all_from(&mut self, first: &str, last: &str) {
        self.drag(self.start(first), self.end(last));
        assert!(self.selected().is_some());
    }
}

#[test]
fn a_press_outside_every_container_clears_and_a_secondary_press_keeps() {
    let mut w = window(
        Mikui::new()
            .child(column().child(Text::new("inside")))
            .child(View::new().class("flex flex-col h-40"))
            .child(Text::new("plain")),
    );
    w.select_all_from("inside", "inside");
    w.app.handle_secondary_press(w.start("inside"));
    assert_eq!(w.selected().as_deref(), Some("inside"));
    w.click(w.start("plain"));
    assert_eq!(w.selected(), None);
    assert!(w.interaction.text_selection.is_none());
}

#[test]
fn a_drag_can_start_on_an_empty_part_of_a_container() {
    let mut w = window(
        Mikui::new().child(
            column()
                .child(Text::new("first"))
                .child(View::new().class("flex flex-col h-40"))
                .child(Text::new("second")),
        ),
    );
    let first = w.rect(w.node("first"));
    w.drag(Point::new(1.0, first.height_end() + 150.0), w.end("second"));
    assert_eq!(w.selected().as_deref(), Some("second"));
}

#[test]
fn a_double_click_takes_the_word_and_a_triple_click_the_line() {
    let mut w = three();
    let at = w.start("three four");
    w.click(at);
    w.press_again(at);
    assert_eq!(w.selected().as_deref(), Some("three"));
    // The word is kept while the pointer moves.
    w.moved(w.end("five"));
    w.release(w.end("five"));
    assert_eq!(w.selected().as_deref(), Some("three"));

    w.click(at);
    w.press_again(at);
    w.release(at);
    w.press_again(at);
    w.release(at);
    assert_eq!(w.selected().as_deref(), Some("three four"));
    // A drag is no first click of a double click.
    w.drag(at, w.end("five"));
    w.press_again(at);
    assert_eq!(w.selected(), None);
}

#[test]
fn a_shift_press_extends_the_selection_of_the_same_container() {
    let mut w = window(
        Mikui::new()
            .child(column().child(Text::new("one")).child(Text::new("two")))
            .child(column().child(Text::new("other"))),
    );
    w.click(w.start("one"));
    w.app.shift_held = true;
    w.click(w.end("two"));
    assert_eq!(w.selected().as_deref(), Some("one\ntwo"));
    w.click(w.end("other"));
    assert_eq!(w.selected(), None, "another container starts again");
}

#[test]
fn a_release_leaves_the_field_and_a_range_in_the_field_wins() {
    let mut w = window(
        Mikui::new().child(
            column()
                .child(TextField::new("typed"))
                .child(Text::new("plain words")),
        ),
    );
    let field = w.node("typed");
    let focused = |w: &Window| {
        w.core
            .as_ref()
            .unwrap()
            .borrow()
            .tree()
            .focused_text_field()
    };
    w.click(w.at("typed", 8.0));
    assert_eq!(focused(&w), Some(field));
    w.drag(w.start("plain words"), w.end("plain words"));
    assert_eq!(focused(&w), None);
    assert_eq!(w.copy().as_deref(), Some("plain words"));

    // Shift+Left in the field takes the selection over.
    w.click(w.at("typed", 200.0));
    assert!(w.interaction.text_selection.is_none() || w.selected().is_none());
    w.drag(w.start("plain words"), w.end("plain words"));
    w.app.handle_text_field_focus_click(Some(field));
    w.app.shift_held = true;
    assert!(w
        .app
        .apply_focused_text_field_key(PhysicalKey::Code(KeyCode::ArrowLeft), None));
    w.app.shift_held = false;
    w.app.rebuild_scene_from_tree();
    assert!(w.interaction.text_selection.is_none());
    assert_eq!(w.highlights(), 1, "that of the field");
    assert_eq!(w.copy().as_deref(), Some("d"));
}

#[test]
fn a_password_value_is_never_copied() {
    let mut w = window(
        Mikui::new().child(
            column()
                .child(Text::new("user"))
                .child(TextField::new("secret").kind(TextFieldKind::Password))
                .child(Text::new("host")),
        ),
    );
    w.click(w.start("user"));
    assert_eq!(w.select_all(), Some(true));
    assert_eq!(w.copy().as_deref(), Some("user\nhost"));

    let field = w.node("secret");
    w.app.handle_text_field_focus_click(Some(field));
    assert_eq!(w.select_all(), None, "the field keeps Select all");
    assert_eq!(w.copy().as_deref(), Some("user\nhost"));
    for key in ["x", "v"] {
        w.app.ctrl_held = true;
        let _ = w.app.try_clipboard_shortcut(&Key::Character(key.into()));
        w.app.ctrl_held = false;
        assert_eq!(w.selected().as_deref(), Some("user\nhost"), "{key}");
    }
    let before = w.clipboard.0.borrow().len();
    w.host_modifier(true);
    assert!(w.app.apply_focused_text_field_logical_key(
        PhysicalKey::Code(KeyCode::KeyA),
        Some(&Key::Character("a".into())),
        Some("a"),
    ));
    w.host_modifier(false);
    assert_eq!(w.copy(), None, "a password with a range copies nothing");
    assert_eq!(w.clipboard.0.borrow().len(), before);
}

#[test]
fn select_all_stays_in_the_container_of_the_selection_or_of_the_focus() {
    let mut w = window(
        Mikui::new()
            .child(column().child(Text::new("one")).child(Text::new("two")))
            .child(
                column()
                    .child(Text::new("three"))
                    .child(Button::new("act"))
                    .child(Text::new("four")),
            )
            .child(Button::new("outside")),
    );
    assert_eq!(w.select_all(), None, "no container");
    w.app.interaction.focused_node = Some(w.node("outside"));
    assert_eq!(w.select_all(), None);
    w.app.interaction.focused_node = Some(w.node("act"));
    assert_eq!(w.select_all(), Some(true));
    assert_eq!(w.selected().as_deref(), Some("three\nfour"));
    assert_eq!(w.select_all(), Some(false), "nothing changes");
    // A click leaves an empty selection, which still names its container.
    w.click(w.start("two"));
    assert_eq!(w.select_all(), Some(true));
    assert_eq!(w.selected().as_deref(), Some("one\ntwo"));
}

#[test]
fn a_selection_survives_a_view_run_and_ends_with_its_text_during_a_drag() {
    let mut w = three();
    w.press(w.start("one two"));
    w.moved(w.end("three four"));
    let first = w.node("one two");
    w.edit_tree(|tree| tree.mark_dirty());
    assert_eq!(w.highlights(), 2);
    w.edit_tree(|tree| assert!(tree.set_text(first, "changed")));
    assert_eq!(w.highlights(), 0);
    w.moved(w.end("five"));
    assert!(!w.dragging_text());
    w.release(w.end("five"));
    assert_eq!(w.selected(), None);
}

#[test]
fn escape_and_focus_loss_end_a_drag_and_keep_what_it_selected() {
    for cancel in [
        (|app: &mut WgpuApp| {
            app.apply_escape_press();
        }) as fn(&mut WgpuApp),
        |app| {
            app.cancel_window_input();
        },
    ] {
        let mut w = three();
        w.press(w.start("one two"));
        w.moved(w.end("one two"));
        cancel(&mut w.app);
        w.moved(w.end("five"));
        w.release(w.end("five"));
        assert_eq!(w.selected().as_deref(), Some("one two"));
    }
}

#[test]
fn a_dialog_that_opens_over_a_selection_ends_the_drag() {
    let mut w = window(
        Mikui::new().child(
            column()
                .child(Text::new("under"))
                .child(Dialog::new("Open", "Title").child(Text::new("inside"))),
        ),
    );
    w.press(w.start("under"));
    w.moved(w.end("under"));
    let trigger = w.node("Open");
    assert!(w.app.open_alert_dialog_if_trigger(trigger));
    w.app.rebuild_scene_from_tree();
    assert!(!w.dragging_text());
    w.moved(Point::new(1.0, 1.0));
    w.release(Point::new(1.0, 1.0));
    assert_eq!(w.selected().as_deref(), Some("under"));
}

#[test]
fn an_open_popover_keeps_a_drag_in_the_page_from_under_it() {
    let mut w = window(
        Mikui::new().child(
            column()
                .child(Popover::new("Open", "Title").child(column().child(Text::new("inside"))))
                .child(Text::new("under"))
                .child(View::new().class("flex flex-col h-96")),
        ),
    );
    w.click(w.at("Open", 8.0));
    w.drag(w.start("inside"), w.end("inside"));
    assert_eq!(w.selected().as_deref(), Some("inside"));
}

#[test]
fn a_zoomed_window_selects_under_the_pointer() {
    let mut w = three();
    w.app.set_ui_scale(1.5);
    w.app.rebuild_scene_from_tree();
    w.drag(w.start("three four"), w.end("three four"));
    assert_eq!(w.selected().as_deref(), Some("three four"));
    w.moved(w.start("five"));
    assert_eq!(w.current_cursor, PointerCursor::Text);
}

#[test]
fn the_wheel_leaves_the_anchor_with_its_text() {
    use mikui_core::components::ScrollArea;

    let mut list = column();
    for line in 0..40 {
        list = list.child(Text::new(format!("line {line}")));
    }
    let mut w = window(Mikui::new().child(ScrollArea::new().class("h-40").child(list)));
    let at = w.start("line 1");
    w.press(at);
    w.moved(w.end("line 2"));
    assert!(w
        .app
        .apply_wheel_at(at, crate::scroll::WheelDelta::Pixels(100.0)));
    w.app.rebuild_scene_from_tree();
    w.moved(at);
    let selected = w.selected().expect("a selection");
    assert!(selected.starts_with("line 1\n"), "{selected:?}");
    assert!(selected.lines().count() > 3, "{selected:?}");
}

#[test]
fn nothing_is_looked_up_in_an_app_without_selectable_text() {
    let mut w = window(
        Mikui::new()
            .child(Text::new("plain"))
            .child(Button::new("act")),
    );
    let at = w.start("plain");
    w.moved(at);
    w.click(at);
    w.press(at);
    w.moved(Point::new(at.x + 80.0, at.y + 30.0));
    w.release(at);
    assert_eq!(w.text_lookups.get(), 0);
    assert_eq!(w.current_cursor, PointerCursor::Default);
    assert!(w.text_gesture.is_none());
}

#[test]
fn a_rebuild_paints_the_selection_and_finds_the_text_under_a_point() {
    let core = Mikui::new().child(
        View::new()
            .class("flex flex-col")
            .selectable(true)
            .child(Text::new("first"))
            .child(Text::new("second")),
    );
    let mut app = window(core);
    let (container, texts) = {
        let core = app.core.as_ref().unwrap().borrow();
        let tree = core.tree();
        let container = tree.get(tree.root()).unwrap().children[0];
        (container, tree.get(container).unwrap().children.clone())
    };
    let rect = |app: &WgpuApp, node| app.layouts.iter().find(|l| l.node == node).unwrap().rect;
    let second = rect(&app, texts[1]);
    let point = Point::new(second.origin.x + 1.0, second.origin.y + 2.0);
    assert_eq!(app.text_at(point), Some((texts[1], 0)));
    assert_eq!(
        app.text_position_in(container, Point::new(0.0, second.height_end() + 500.0)),
        Some(TextPosition::Node {
            node: texts[1],
            offset: 6
        })
    );

    assert_eq!(app.highlights(), 0);
    {
        let owner = app.core.as_ref().unwrap().clone();
        let mut core = owner.borrow_mut();
        assert!(app.interaction.select_all(core.tree_mut(), container));
    }
    app.rebuild_scene_from_tree();
    assert_eq!(app.highlights(), 2);
    assert!(app.interaction.viewport_width.is_some());

    // A changed source ends the selection in the frame that shows it.
    {
        let owner = app.core.as_ref().unwrap().clone();
        let mut core = owner.borrow_mut();
        assert!(matches!(
            core.tree().get(texts[0]).unwrap().kind,
            NodeKind::Text(_)
        ));
        assert!(core.tree_mut().set_text(texts[0], "changed"));
    }
    app.rebuild_scene_from_tree();
    assert_eq!(app.highlights(), 0);
    assert!(app.interaction.text_selection.is_none());
}

/// A text under an open panel, or behind the backdrop of a dialog, is not
/// found; a text in the panel is.
#[test]
fn an_open_overlay_keeps_the_pointer_from_the_text_under_it() {
    let inside = || View::new().selectable(true).child(Text::new("inside"));
    for (name, core) in [
        (
            "popover",
            Mikui::new().child(
                View::new()
                    .class("flex flex-col")
                    .selectable(true)
                    .child(Popover::new("Open", "Title").child(inside()))
                    .child(Text::new("under"))
                    .child(View::new().class("flex flex-col h-96")),
            ),
        ),
        (
            "dialog",
            Mikui::new().child(
                View::new()
                    .class("flex flex-col")
                    .selectable(true)
                    .child(Text::new("under"))
                    .child(Dialog::new("Open", "Title").child(inside())),
            ),
        ),
    ] {
        let mut app = window(core);
        let under = app.node("under");
        // Well inside the line: a panel's rounded corner leaves the very
        // start of a line under it uncovered.
        let mut point = app.start("under");
        point.x += 20.0;
        let found = |app: &WgpuApp, point| app.text_at(point).map(|(node, _)| node);
        assert_eq!(found(&app, point), Some(under), "{name}");
        app.click(app.start("Open"));
        let inside = app.node("inside");
        assert_eq!(
            app.text_at(app.start("inside")),
            Some((inside, 0)),
            "{name}"
        );
        assert_eq!(found(&app, point), None, "{name}");
    }
}

#[cfg(all(target_os = "macos", feature = "appkit-host"))]
mod appkit {
    use mikui_core::components::LowerToTree;
    use mikui_core::components::ToastViewport;
    use mikui_core::headless::toast::{ToastTarget, ToastVariant};
    use mikui_native::appkit::{AppKitInput, AppKitPointerPosition};

    use super::*;
    use crate::app::AppKitChord;

    /// Mac virtual key codes of the physical A and C keys.
    const MAC_A: u16 = 0;
    const MAC_C: u16 = 8;

    fn position(window: &Window, point: Point) -> AppKitPointerPosition {
        let scale = f64::from(window.ui_scale);
        AppKitPointerPosition {
            logical: [f64::from(point.x) * scale, f64::from(point.y) * scale],
            scale_factor: 1.0,
        }
    }

    fn button(window: &mut Window, point: Point, pressed: bool) {
        let position = position(window, point);
        window
            .app
            .dispatch_appkit_pointer(AppKitInput::PointerButton {
                position,
                button: 0,
                pressed,
            });
    }

    fn moved(window: &mut Window, point: Point) {
        let position = position(window, point);
        window
            .app
            .dispatch_appkit_pointer(AppKitInput::PointerMoved { position });
    }

    fn command(window: &mut Window, code: u16, text: &str) {
        let chord = AppKitChord {
            command: true,
            ..Default::default()
        };
        window.app.appkit_shortcut_key(code, chord, Some(text));
    }

    #[test]
    fn a_drag_selects_outside_the_window_too_and_asks_for_frames() {
        let mut w = three();
        let (from, to) = (w.start("one two"), w.end("three four"));
        button(&mut w, from, true);
        // The first move is already outside the window.
        moved(&mut w, Point::new(5000.0, 5000.0));
        assert_eq!(w.selected().as_deref(), Some("one two\nthree four\nfive"));
        assert!(w.app.update_frame());
        assert_eq!(w.highlights(), 3);
        assert_eq!(w.current_cursor, PointerCursor::Text);
        moved(&mut w, to);
        assert!(w.app.update_frame());
        assert_eq!(w.highlights(), 2);
        moved(&mut w, to);
        assert!(!w.app.update_frame(), "nothing changed");
        button(&mut w, to, false);
        assert_eq!(w.selected().as_deref(), Some("one two\nthree four"));
    }

    #[test]
    fn a_zoomed_drag_and_a_shift_press() {
        let mut w = three();
        w.app.set_ui_scale(1.5);
        w.app.rebuild_scene_from_tree();
        let (from, to) = (w.start("one two"), w.end("one two"));
        button(&mut w, from, true);
        moved(&mut w, to);
        button(&mut w, to, false);
        assert_eq!(w.selected().as_deref(), Some("one two"));
        w.app.shift_held = true;
        let last = w.end("five");
        button(&mut w, last, true);
        button(&mut w, last, false);
        assert_eq!(w.selected().as_deref(), Some("one two\nthree four\nfive"));
    }

    #[test]
    fn command_a_and_c_work_on_latin_and_other_layouts() {
        for (all, copy) in [("a", "c"), ("ф", "с")] {
            let mut w = three();
            let at = w.start("one two");
            button(&mut w, at, true);
            button(&mut w, at, false);
            w.app.rebuild_scene_from_tree();
            command(&mut w, MAC_C, copy);
            assert!(w.clipboard.0.borrow().is_empty(), "nothing is selected");
            command(&mut w, MAC_A, all);
            assert!(w.app.update_frame(), "{all}");
            assert_eq!(w.highlights(), 3);
            command(&mut w, MAC_A, all);
            assert!(!w.app.update_frame(), "nothing changed");
            command(&mut w, MAC_C, copy);
            assert_eq!(*w.clipboard.0.borrow(), ["one two\nthree four\nfive"]);
        }
    }

    #[test]
    fn a_toast_claims_the_press_and_the_cursor_over_a_text() {
        let mut core = Mikui::new();
        let registry = core.registry().clone();
        let tree = core.tree_mut();
        let container = tree.push_view(tree.root(), "flex flex-col").unwrap();
        tree.set_selectable(container, Some(true));
        for line in 0..30 {
            tree.push_text(
                container,
                format!("line {line} {}", "x".repeat(90)),
                mikui_runtime::TextVariant::Body,
                "",
            )
            .unwrap();
        }
        let mount = ToastViewport::default()
            .lower_to_tree(tree, tree.root(), &registry)
            .unwrap();
        let mut w = window(core);
        w.app.set_surface_size(600, 400, 1.0);
        w.app
            .push_toast(mount, ToastVariant::Info, "Saved", None)
            .unwrap();
        assert!(w.app.update_frame());
        w.app
            .handle_render_outcome_for_redraw(crate::render::RenderOutcome::Drawn);
        let id = w.toast_stack(mount).unwrap().stack().active()[0].id;
        let at = w
            .toast_stack(mount)
            .unwrap()
            .layout()
            .hit_regions
            .iter()
            .find(|hit| hit.target == ToastTarget::MarkRead(id))
            .unwrap()
            .rect
            .center();
        assert!(w.app.text_at(at).is_some(), "a text is under the toast");

        moved(&mut w, at);
        assert_eq!(w.current_cursor, PointerCursor::Pointer);
        button(&mut w, at, true);
        assert!(w.text_gesture.is_none());
        assert!(w.interaction.text_selection.is_none());
        button(&mut w, at, false);
    }
}

#[test]
fn a_double_click_on_the_end_of_a_word_takes_that_word() {
    let mut w = three();
    let word = w.node("three four");
    let y = w.start("three four").y;
    // The first x at which the second word is under the pointer is just past
    // the space; walk back from there to the last letter of the first.
    let left = w.rect(word).origin.x;
    let space = (0..400)
        .map(|x| left + x as f32 * 0.5)
        .find(|&x| w.text_at(Point::new(x, y)) == Some((word, 5)))
        .expect("the space");
    let at = Point::new(space - 0.5, y);
    w.click(at);
    w.press_again(at);
    assert_eq!(w.selected().as_deref(), Some("three"));
}

#[test]
fn a_text_changed_before_the_next_walk_ends_the_selection_at_once() {
    for copies in [false, true] {
        let mut w = three();
        w.press(w.start("one two"));
        w.moved(w.end("three four"));
        let first = w.node("one two");
        let owner = w.core.as_ref().unwrap().clone();
        assert!(owner.borrow_mut().tree_mut().set_text(first, "changed"));
        if copies {
            assert_eq!(w.copy(), None);
        } else {
            w.moved(w.end("five"));
        }
        assert_eq!(w.selected(), None, "{copies}");
        w.release(w.end("five"));
        assert_eq!(w.selected(), None, "{copies}");
    }
}

#[test]
fn the_row_under_the_pointer_is_hovered_again_after_a_drag() {
    let mut w = window(
        Mikui::new()
            .child(column().child(Text::new("words")))
            .child(Button::new("act")),
    );
    let button = w.node("act");
    let over = w.at("act", 8.0);
    w.press(w.start("words"));
    w.moved(over);
    assert_eq!(w.interaction.hovered_node, None);
    w.release(over);
    assert_eq!(w.interaction.hovered_node, Some(button));
    assert_ne!(w.current_cursor, PointerCursor::Text);
}

#[cfg(all(feature = "slug", feature = "opentype-shaping"))]
#[test]
fn a_right_to_left_drag_takes_the_words_it_passes() {
    let text = "السلام عليكم";
    let mut w = window(Mikui::new().child(column().child(Text::new(text))));
    // Fonts that hold Arabic and lay it out from the right.
    let mut system = mikui_text::CompositeTextSystem::new();
    let mut face = |bytes: &'static [u8]| {
        system
            .register_sfnt_face(std::sync::Arc::from(bytes), 0)
            .unwrap()
    };
    let regular = face(include_bytes!(
        "../../../../text/tests/fixtures/lato/Lato-Regular.ttf"
    ));
    let fallback = face(include_bytes!(
        "../../../../text/tests/fixtures/amiri/Amiri-Regular.ttf"
    ));
    system.set_fallback_chain(regular, &[fallback]).unwrap();
    system.enable_bidi_labels();
    w.app.set_text_system(std::sync::Arc::new(system));
    w.app.set_slug_font_id(Some(regular));
    w.app.set_slug_font_id_bold(None);
    w.app.set_slug_font_id_medium(None);
    w.app.rebuild_scene_from_tree();
    let node = w.node(text);
    let rect = w.rect(node);
    let y = w.start(text).y;
    let under = |w: &Window, x| w.text_at(Point::new(x, y)).map(|(_, offset)| offset);
    // The glyphs, wherever the line is aligned.
    let xs: Vec<f32> = (0..(rect.size.width * 2.0) as usize)
        .map(|x| rect.origin.x + x as f32 * 0.5)
        .collect();
    // The first word of the source is on the right.
    let space = text.find(' ').unwrap();
    let from = *xs
        .iter()
        .rfind(|&&x| under(&w, x) == Some(0))
        .expect("the first letter");
    let to = *xs
        .iter()
        .find(|&&x| under(&w, x) == Some(space))
        .expect("the space");
    assert!(to < from, "laid out from the right: {to} {from}");
    w.drag(Point::new(from + 0.5, y), Point::new(to, y));
    let selected = w.copy().expect("a selection");
    assert!(
        selected.starts_with("السلام") && !selected.contains("عليكم"),
        "{selected:?}"
    );
}

#[cfg(winit_shell)]
#[test]
fn a_toast_claims_the_press_and_the_cursor_on_winit() {
    use mikui_core::components::{LowerToTree, ToastViewport};
    use mikui_core::headless::toast::{ToastTarget, ToastVariant};

    use crate::platform::{DeviceId, ElementState, MouseButton};

    let mut core = Mikui::new();
    let registry = core.registry().clone();
    let tree = core.tree_mut();
    let container = tree.push_view(tree.root(), "flex flex-col").unwrap();
    tree.set_selectable(container, Some(true));
    for line in 0..30 {
        let line = format!("line {line} {}", "x".repeat(90));
        tree.push_text(container, line, mikui_runtime::TextVariant::Body, "")
            .unwrap();
    }
    let mount = ToastViewport::default()
        .lower_to_tree(tree, tree.root(), &registry)
        .unwrap();
    let mut w = window(core);
    w.app.set_surface_size(600, 400, 1.0);
    w.app
        .push_toast(mount, ToastVariant::Info, "Saved", None)
        .unwrap();
    assert!(w.app.update_frame());
    w.app
        .handle_render_outcome_for_redraw(crate::render::RenderOutcome::Drawn);
    let id = w.toast_stack(mount).unwrap().stack().active()[0].id;
    let at = w
        .toast_stack(mount)
        .unwrap()
        .layout()
        .hit_regions
        .iter()
        .find(|hit| hit.target == ToastTarget::MarkRead(id))
        .unwrap()
        .rect
        .center();
    assert!(w.text_at(at).is_some(), "a text is under the toast");

    w.moved(at);
    assert_eq!(w.current_cursor, PointerCursor::Pointer);
    for state in [ElementState::Pressed, ElementState::Released] {
        w.app.own_window_event(
            WindowEvent::MouseInput {
                device_id: DeviceId::dummy(),
                state,
                button: MouseButton::Left,
            },
            &mut None,
        );
        assert!(w.text_gesture.is_none());
        assert!(w.interaction.text_selection.is_none());
    }
}
