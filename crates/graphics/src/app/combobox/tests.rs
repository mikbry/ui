use super::*;
use crate::platform::{Ime, MouseScrollDelta};
use crate::{Size, WgpuRendererRegistry};
use mikui_core::components::{Combobox, Mikui, TextField};
use std::cell::RefCell;
use std::rc::Rc;
use std::time::Instant;

struct Fixture {
    app: WgpuApp,
    editor: NodeId,
    id: NodeId,
    hits: Rc<RefCell<Vec<usize>>>,
}

impl Fixture {
    fn new() -> Self {
        let hits = Rc::new(RefCell::new(Vec::new()));
        let log = Rc::clone(&hits);
        let combo = Combobox::new("Fruit")
            .item("Apple")
            .item_disabled("Apricot")
            .item("Avocado")
            .item("Banana")
            .item("Pear")
            .item("Plum")
            .item("Mango")
            .item("Kiwi")
            .item("桃")
            .value(3)
            .empty_message("Nothing here")
            .on_select(move |i| log.borrow_mut().push(i));
        let core = Mikui::new()
            .child(combo)
            .child(Combobox::new("Disabled").item("A").disabled(true))
            .child(TextField::new("After"));
        let mut app = WgpuApp::with_app_tree(core, WgpuRendererRegistry::with_defaults());
        app.set_surface_size(480, 320, 1.);
        app.rebuild_scene_from_tree();
        let order = app.focus_order();
        assert_eq!(order.len(), 2);
        let editor = order[0];
        let id = app
            .core()
            .unwrap()
            .borrow()
            .tree()
            .get(editor)
            .unwrap()
            .parent
            .unwrap();
        Self {
            app,
            editor,
            id,
            hits,
        }
    }

    fn state(&self) -> Snapshot {
        snapshot(
            self.app
                .core()
                .unwrap()
                .borrow()
                .tree()
                .get(self.id)
                .unwrap(),
        )
        .unwrap()
    }

    fn field(&self) -> mikui_runtime::TextFieldProps {
        let core = self.app.core().unwrap().borrow();
        let NodeKind::TextField(field) = &core.tree().get(self.editor).unwrap().kind else {
            panic!()
        };
        field.clone()
    }

    fn tab(&mut self) {
        assert!(self.app.apply_tab_press(false));
        self.app.rebuild_scene_from_tree();
    }

    fn key(&mut self, code: KeyCode) {
        assert!(self.app.combobox_key(PhysicalKey::Code(code), false, false));
        self.app.rebuild_scene_from_tree();
    }

    fn input(&mut self, text: &str) {
        assert!(self
            .app
            .apply_focused_text_field_key(PhysicalKey::Code(KeyCode::KeyA), Some(text)));
        self.app.rebuild_scene_from_tree();
    }

    fn compose(&mut self) {
        self.app.ime_target = Some(self.editor);
        self.app.apply_text_field_ime(Ime::Enabled);
        assert!(self
            .app
            .apply_text_field_ime(Ime::Preedit("桃".into(), Some((3, 3)))));
        self.app.rebuild_scene_from_tree();
    }

    fn row(&self, slot: usize) -> Point {
        let popup = self.app.comboboxes.popup.as_ref().unwrap();
        let rect = popup.rect.inset(self.app.theme.panel_compact().padding);
        Point::new(
            rect.center().x,
            rect.origin.y + (slot as f32 + 0.5) * popup.row_height,
        )
    }

    fn click(&mut self, point: Point) {
        self.app.handle_mouse_press(point, Instant::now());
        self.app.rebuild_scene_from_tree();
        self.app.handle_mouse_release(point);
        self.app.rebuild_scene_from_tree();
    }
}

#[test]
fn editor_filters_wraps_confirms_once_and_restores_focus() {
    let mut f = Fixture::new();
    assert_eq!(f.field().value, "Banana");
    f.tab();
    f.input("A");
    assert_eq!(f.state().model.query(), "A");
    f.key(KeyCode::ArrowDown);
    assert_eq!(f.state().model.selected_index(), Some(2));
    f.key(KeyCode::Enter);
    assert_eq!(*f.hits.borrow(), [2]);
    assert_eq!(f.field().value, "Avocado");
    assert_eq!(f.app.focused_node, Some(f.editor));
    f.key(KeyCode::ArrowUp);
    assert_eq!(f.field().value, "A");
    f.key(KeyCode::ArrowUp);
    f.key(KeyCode::ArrowUp);
    assert_eq!(f.state().model.selected_index(), Some(6));
    assert!(f.app.apply_escape_press());
    f.app.rebuild_scene_from_tree();
    assert_eq!(f.field().value, "Avocado");
    assert_eq!(f.app.focused_node, Some(f.editor));
    f.input("apri");
    f.key(KeyCode::Enter);
    assert!(f.state().model.is_open());
    f.input("x");
    f.key(KeyCode::Enter);
    assert!(f
        .app
        .scene
        .primitives
        .iter()
        .any(|p| matches!(p, crate::types::Primitive::Text(t) if t.content == "Nothing here")));
    f.tab();
    assert!(!f.state().model.is_open());
    assert_eq!(f.app.focused_node, Some(f.app.focus_order()[1]));
    assert_eq!(*f.hits.borrow(), [2]);
}

#[test]
fn popup_owns_disabled_and_cancelled_presses_and_reveals_keyboard_target() {
    let mut f = Fixture::new();
    let trigger = f
        .app
        .hit_tests
        .iter()
        .find(|h| h.node == f.editor)
        .unwrap()
        .rect
        .center();
    f.click(trigger);
    f.click(f.row(1));
    let first = f.row(0);
    f.app.handle_mouse_press(first, Instant::now());
    f.app.handle_mouse_release(f.row(2));
    f.app.handle_mouse_press(first, Instant::now());
    f.app.handle_cursor_left();
    f.app.handle_mouse_release(first);
    assert!(f.hits.borrow().is_empty());
    assert_eq!(f.app.focused_node, Some(f.editor));
    f.app
        .pointer
        .update_cursor_raw(first.x as f64, first.y as f64);
    assert!(f
        .app
        .apply_wheel_to_scroll_area(MouseScrollDelta::LineDelta(0., -100.)));
    f.app.rebuild_scene_from_tree();
    let scroll = f.app.comboboxes.scroll;
    assert!(scroll.offset() > 0.);
    assert_eq!(scroll.offset(), scroll.max_offset());
    f.key(KeyCode::ArrowUp);
    assert_eq!(f.state().model.selected_index(), Some(2));
    let popup = f.app.comboboxes.popup.as_ref().unwrap();
    assert_eq!(popup.row_at(f.row(0)).unwrap().index, 2);
    f.click(f.row(0));
    assert_eq!(*f.hits.borrow(), [2]);
    assert_eq!(f.field().value, "Avocado");
    f.click(trigger);
    f.click(Point::new(300., 310.));
    assert!(!f.state().model.is_open());
    assert_eq!(f.app.focused_node, None);
}

#[test]
fn spinner_frame_preserves_a_pressed_combobox_result() {
    use mikui_core::components::{LowerToTree, Spinner};

    let mut f = Fixture::new();
    {
        let mut core = f.app.core().unwrap().borrow_mut();
        let registry = core.registry().clone();
        let tree = core.tree_mut();
        Spinner::new()
            .lower_to_tree(tree, tree.root(), &registry)
            .unwrap();
    }
    f.tab();
    f.key(KeyCode::ArrowDown);
    let row = f.row(2);
    f.app.handle_mouse_press(row, Instant::now());
    f.app.rebuild_scene_from_tree();
    let next = f.app.animations.deadline().unwrap();
    assert!(f.app.animations.tick(&mut f.app.scene, next));
    f.app.handle_mouse_release(row);
    f.app.rebuild_scene_from_tree();
    assert_eq!(*f.hits.borrow(), [2]);
    assert_eq!(f.field().value, "Avocado");
    assert_eq!(f.app.focused_node, Some(f.editor));
    assert!(!f.state().model.is_open());
    assert!(f.app.animations.deadline().is_some());
}

#[test]
fn preedit_is_transient_and_escape_cancels_composition_before_popup() {
    let mut f = Fixture::new();
    f.tab();
    f.key(KeyCode::ArrowDown);
    f.compose();
    f.key(KeyCode::Enter);
    assert!(f.hits.borrow().is_empty());
    assert_eq!(f.state().model.query(), "");
    assert!(f.app.apply_escape_press());
    assert!(f.state().model.is_open());
    assert!(!f.app.apply_text_field_ime(Ime::Commit("stale".into())));
    f.app.flush_native_text_field_ime();
    f.app.apply_text_field_ime(Ime::Enabled);
    assert!(f.app.apply_text_field_ime(Ime::Commit("桃".into())));
    f.app.rebuild_scene_from_tree();
    assert_eq!(f.state().model.query(), "桃");
    f.key(KeyCode::Enter);
    assert_eq!(*f.hits.borrow(), [8]);
}

#[test]
fn composing_popup_press_owns_release_after_native_ime_reset() {
    let mut f = Fixture::new();
    f.tab();
    f.input("A");
    f.compose();
    let row = f.row(0);
    assert!(f.app.handle_mouse_press(row, Instant::now()));
    assert!(f.app.preedit.is_none());
    f.app.rebuild_scene_from_tree();
    f.app.flush_native_text_field_ime();
    assert!(!f.app.apply_text_field_ime(Ime::Commit("stale".into())));
    f.app.handle_mouse_release(row);
    f.app.rebuild_scene_from_tree();
    assert!(f.hits.borrow().is_empty());
    assert_eq!(f.state().model.value(), Some(3));
    assert_eq!(f.state().model.query(), "A");
    assert!(f.state().model.is_open());
    assert_eq!(f.app.focused_node, Some(f.editor));

    f.click(row);
    assert_eq!(*f.hits.borrow(), [0]);
    assert_eq!(f.field().value, "Apple");
}

#[test]
fn composing_release_cannot_blur_new_focus_or_survive_window_cancellation() {
    let mut f = Fixture::new();
    f.tab();
    f.key(KeyCode::ArrowDown);
    f.compose();
    let row = f.row(0);
    f.app.handle_mouse_press(row, Instant::now());
    f.app.handle_cursor_left();
    f.tab();
    let after = f.app.focus_order()[1];
    f.app.handle_mouse_release(row);
    assert_eq!(f.app.focused_node, Some(after));
    assert!(!f.state().model.is_open());
    assert!(f.hits.borrow().is_empty());

    f.tab();
    f.key(KeyCode::ArrowDown);
    f.app.flush_native_text_field_ime();
    f.compose();
    f.app.handle_mouse_press(f.row(0), Instant::now());
    assert!(f.app.blur_combobox());
    f.app.rebuild_scene_from_tree();
    f.tab();
    f.key(KeyCode::ArrowDown);
    f.app.handle_mouse_release(f.row(0));
    assert_eq!(f.app.focused_node, Some(f.editor));
    assert!(f.hits.borrow().is_empty());
    f.click(f.row(2));
    assert_eq!(*f.hits.borrow(), [2]);
}

#[test]
fn composing_outside_press_still_focuses_an_unrelated_field() {
    let mut f = Fixture::new();
    // Keep the other field exposed beside the open results.
    f.app
        .core()
        .unwrap()
        .borrow_mut()
        .tree_mut()
        .set_class(f.id, "w-32")
        .unwrap();
    f.tab();
    f.key(KeyCode::ArrowDown);
    f.compose();
    let after = f.app.focus_order()[1];
    let point = f
        .app
        .hit_tests
        .iter()
        .find(|h| h.node == after)
        .unwrap()
        .rect
        .center();
    assert!(!crate::types::rect_contains(
        f.app.comboboxes.popup.as_ref().unwrap().rect,
        point
    ));
    f.click(point);
    assert!(f.app.preedit.is_none());
    assert_eq!(f.app.focused_node, Some(after));
    assert!(!f.state().model.is_open());
    assert!(f.hits.borrow().is_empty());
}

#[test]
fn narrow_popup_clips_rows_and_blocks_hits_only_inside_its_bounds() {
    use crate::{pointer::hit_entry, types::Primitive, Rect};
    let mut f = Fixture::new();
    f.tab();
    f.key(KeyCode::ArrowDown);
    f.app.resize_scene_viewport(Size::new(72., 150.));
    let popup = f.app.comboboxes.popup.as_ref().unwrap();
    let rect = popup.rect;
    let viewport = Rect::new(Point::new(0., 0.), f.app.scene.viewport);
    assert_eq!(rect.intersect(viewport), rect);
    assert!(f
        .app
        .scene
        .primitives
        .iter()
        .any(|p| matches!(p, Primitive::PushClip(r) if *r == rect)));
    let row = f.row(0);
    let edge = Point::new(rect.width_end() - 1., row.y);
    let outside = Point::new(rect.width_end() + 1., row.y);
    assert!(popup.row_at(edge).is_none());
    assert!(popup.row_at(outside).is_none());
    assert_eq!(hit_entry(&f.app.hit_tests, edge).unwrap().node, f.id);
    assert!(hit_entry(&f.app.hit_tests, outside).is_none_or(|hit| hit.node != f.id));
    f.click(edge);
    assert!(f.hits.borrow().is_empty());
    assert_eq!(f.app.focused_node, Some(f.editor));
    f.app.resize_scene_viewport(Size::new(10., 150.));
    assert!(f.app.comboboxes.popup.is_none());
    assert!(f.app.hit_tests.iter().all(|hit| hit.node != f.id));
    assert!(f.app.apply_escape_press());
    assert!(!f.state().model.is_open());
    assert_eq!(f.app.focused_node, Some(f.editor));
}

#[test]
fn stale_rows_cannot_commit_after_filter_resize_or_removal() {
    let mut f = Fixture::new();
    f.tab();
    f.key(KeyCode::ArrowDown);
    f.app.handle_mouse_press(f.row(0), Instant::now());
    f.input("A");
    f.app.handle_mouse_release(f.row(0));
    f.app.handle_mouse_press(f.row(0), Instant::now());
    f.app.resize_scene_viewport(Size::new(280., 140.));
    assert!(f.app.comboboxes.popup.as_ref().unwrap().rect.height_end() <= 140.);
    f.app.handle_mouse_release(f.row(0));
    let point = f.row(0);
    f.app.handle_mouse_press(point, Instant::now());
    f.app
        .core()
        .unwrap()
        .borrow_mut()
        .tree_mut()
        .remove_node(f.id);
    f.app.update_frame();
    f.app.handle_mouse_release(point);
    assert!(f.app.comboboxes.popup.is_none());
    assert!(f.hits.borrow().is_empty());
}

#[test]
fn hiding_disabling_and_window_blur_retire_the_open_editor() {
    let mut f = Fixture::new();
    let core = Rc::clone(f.app.core().unwrap());
    f.tab();
    f.input("a");
    let row = f.row(0);
    f.app.handle_mouse_press(row, Instant::now());
    assert!(f.app.cancel_window_input());
    f.app.update_frame();
    f.app.handle_mouse_release(row);
    assert!(!f.state().model.is_open());
    assert_eq!(core.borrow().tree().focused_text_field(), None);
    assert!(f.hits.borrow().is_empty());

    f.tab();
    f.key(KeyCode::ArrowDown);
    core.borrow_mut()
        .tree_mut()
        .set_class(f.id, "hidden")
        .unwrap();
    f.app.update_frame();
    assert!(f.app.comboboxes.popup.is_none());
    assert_eq!(f.app.focused_node, None);
    core.borrow_mut().tree_mut().set_class(f.id, "").unwrap();
    f.app.update_frame();
    f.tab();
    f.key(KeyCode::ArrowDown);
    assert_eq!(f.field().value, "a");
    {
        let mut core = core.borrow_mut();
        let tree = core.tree_mut();
        let NodeKind::Custom { props, .. } = &tree.get(f.id).unwrap().kind else {
            panic!()
        };
        let mut changed = props.clone();
        changed["disabled"] = true.into();
        tree.set_custom_props(f.id, &changed);
    }
    f.app.update_frame();
    assert!(f.field().disabled);
    assert!(!f.state().model.is_open());
    assert!(!f.app.focus_order().contains(&f.editor));
    assert_eq!(f.app.focused_node, None);
    assert!(!f.app.update_frame());
}

#[test]
fn action_can_remove_its_owner_after_confirm() {
    let mut app = WgpuApp::with_app_tree(Mikui::new(), WgpuRendererRegistry::with_defaults());
    let core = Rc::clone(app.core().unwrap());
    let weak = Rc::downgrade(&core);
    let combo = Combobox::new("Number").item("One").on_select(move |i| {
        assert_eq!(i, 0);
        let core = weak.upgrade().unwrap();
        let mut core = core.borrow_mut();
        let tree = core.tree_mut();
        let id = tree.get(tree.root()).unwrap().children[0];
        let model = snapshot(tree.get(id).unwrap()).unwrap().model;
        assert_eq!(model.value(), Some(0));
        assert!(!model.is_open());
        tree.remove_node(id);
    });
    *core.borrow_mut() = Mikui::new().child(combo);
    app.rebuild_scene_from_tree();
    assert!(app.apply_tab_press(false));
    app.rebuild_scene_from_tree();
    for code in [KeyCode::ArrowDown, KeyCode::Enter] {
        assert!(app.combobox_key(PhysicalKey::Code(code), false, false));
        app.rebuild_scene_from_tree();
    }
    assert!(app.focus_order().is_empty());
    assert_eq!(app.focused_node, None);
    assert!(app.comboboxes.popup.is_none());
}

#[test]
fn typed_selection_replacement_and_caret_motion_keep_the_filter_in_sync() {
    let mut f = Fixture::new();
    f.tab();
    f.input("Ax");
    f.app.shift_held = true;
    assert!(f
        .app
        .apply_focused_text_field_key(PhysicalKey::Code(KeyCode::ArrowLeft), None));
    f.app.rebuild_scene_from_tree();
    f.app.shift_held = false;
    assert_eq!(f.field().anchor, Some(2));
    f.input("vo");
    assert_eq!(f.state().model.query(), "Avo");
    assert_eq!(f.field().caret, 3);
    f.click(f.row(0));
    assert_eq!(*f.hits.borrow(), [2]);
}

#[cfg(feature = "gpu-tests")]
#[test]
fn retained_combobox_native_readback() {
    use crate::{capture_scene_rgba, OffscreenRenderer};
    let mut f = Fixture::new();
    #[cfg(feature = "slug")]
    let font = {
        let mut fonts = crate::CompositeTextSystem::new();
        let data = include_bytes!("../../../../text/tests/fixtures/lato/Lato-Regular.ttf");
        let font = fonts
            .register_sfnt_face(std::sync::Arc::from(data.as_slice()), 0)
            .unwrap();
        f.app.set_text_system(std::sync::Arc::new(fonts));
        f.app.set_slug_font_id(Some(font));
        Some(font)
    };
    #[cfg(not(feature = "slug"))]
    let font = None;
    let backend = if cfg!(target_os = "macos") {
        wgpu::Backend::Metal
    } else {
        wgpu::Backend::Vulkan
    };
    let gpu = OffscreenRenderer::with_backends(backend.into(), 480, 320)
        .expect("native Combobox adapter");
    assert_eq!(gpu.adapter_info().backend, backend);
    eprintln!("Combobox readback {:?}, font {font:?}", gpu.adapter_info());
    let capture =
        |app: &WgpuApp| capture_scene_rgba(&gpu, app.scene(), &**app.text_system(), font).unwrap();
    f.tab();
    let closed = capture(&f.app);
    f.key(KeyCode::ArrowDown);
    let open = capture(&f.app);
    let y = f.row(0).y as usize;
    let band = (y - 7) * 480 * 4..(y + 7) * 480 * 4;
    assert_ne!(open[band.clone()], closed[band.clone()]);
    f.input("ki");
    let filtered = capture(&f.app);
    assert_ne!(open[band.clone()], filtered[band.clone()]);
    // Same panel and highlight, different glyphs in the first row.
    assert!(f
        .app
        .apply_focused_text_field_key(PhysicalKey::Code(KeyCode::Backspace), None));
    assert!(f
        .app
        .apply_focused_text_field_key(PhysicalKey::Code(KeyCode::Backspace), None));
    f.input("pe");
    let pear = capture(&f.app);
    assert_ne!(pear[band.clone()], filtered[band.clone()]);
    f.input("x");
    let empty = capture(&f.app);
    assert_ne!(empty[band.clone()], pear[band.clone()]);
    assert!(f.app.apply_escape_press());
    f.app.rebuild_scene_from_tree();
    assert_eq!(capture(&f.app)[band.clone()], closed[band]);
}

#[test]
fn toast_paints_above_the_popup_without_taking_editor_focus() {
    use crate::platform::{DeviceId, ElementState, MouseButton};
    use mikui_core::{
        components::{LowerToTree, ToastViewport},
        headless::toast::ToastVariant,
    };
    #[cfg(winit_shell)]
    use winit::event::WindowEvent;
    let mut f = Fixture::new();
    f.tab();
    f.key(KeyCode::ArrowDown);
    let mount = {
        let mut core = f.app.core().unwrap().borrow_mut();
        let registry = core.registry().clone();
        let tree = core.tree_mut();
        ToastViewport::default()
            .lower_to_tree(tree, tree.root(), &registry)
            .unwrap()
    };
    let row = f.row(0);
    f.app.handle_mouse_press(row, Instant::now());
    assert!(f.app.comboboxes.press.is_some());
    f.app
        .push_toast(mount, ToastVariant::Info, "Saved", None)
        .unwrap();
    f.app.rebuild_scene_from_tree();
    let position = |label| {
        f.app
            .scene
            .primitives
            .iter()
            .position(|p| matches!(p, crate::Primitive::Text(t) if t.content == label))
            .unwrap()
    };
    assert!(position("Apple") < position("Saved"));
    f.app
        .handle_render_outcome_for_redraw(crate::render::RenderOutcome::Drawn);
    let toast = f.app.toast_stack(mount).unwrap().layout().hit_regions[0]
        .rect
        .center();
    f.app
        .pointer
        .update_cursor_raw(toast.x.into(), toast.y.into());
    assert!(f.app.route_toast(&WindowEvent::MouseInput {
        device_id: DeviceId::dummy(),
        button: MouseButton::Left,
        state: ElementState::Released,
    }));
    assert!(!f.app.combobox_release(row));
    assert!(f.hits.borrow().is_empty());
    assert_eq!(f.app.focused_node, Some(f.editor));
    assert!(f.state().model.is_open());
}

#[test]
fn popover_child_owns_results_outside_the_panel_and_dismisses_first() {
    use mikui_core::components::Popover;
    let core = Mikui::new().child(
        Popover::new("Show", "Settings").child(Combobox::new("Fruit").item("Apple").item("Pear")),
    );
    let mut app = WgpuApp::with_app_tree(core, WgpuRendererRegistry::with_defaults());
    app.resize_scene_viewport(Size::new(480., 420.));
    let trigger = app.focus_order()[0];
    assert!(app.activate_popover(trigger));
    app.rebuild_scene_from_tree();
    let editor = app.focused_node().unwrap();
    let open = |app: &mut WgpuApp| {
        assert!(app.open_combobox(editor));
        app.rebuild_scene_from_tree();
    };
    open(&mut app);
    let popup = app.comboboxes.popup.as_ref().unwrap();
    let rect = popup.rect.inset(app.theme.panel_compact().padding);
    let result = Point::new(rect.center().x, rect.origin.y + popup.row_height * 1.5);
    assert!(app.popover_outside(result));
    assert!(app.handle_mouse_press(result, Instant::now()));
    assert!(app.handle_mouse_release(result));
    app.rebuild_scene_from_tree();
    let core = app.core().unwrap().borrow();
    let (_, state) = owner(core.tree(), editor).unwrap();
    assert_eq!(state.model.value(), Some(1));
    drop(core);

    open(&mut app);
    let outside = Point::new(479., 419.);
    assert!(app.handle_mouse_press(outside, Instant::now()));
    app.handle_mouse_release(outside);
    app.rebuild_scene_from_tree();
    assert!(app.comboboxes.popup.is_none());
    assert_eq!(app.focused_node(), Some(editor));
    open(&mut app);
    assert!(app.apply_escape_press());
    app.rebuild_scene_from_tree();
    assert!(app.comboboxes.popup.is_none());
    assert_eq!(app.focused_node(), Some(editor));
    assert!(app.apply_escape_press());
    app.rebuild_scene_from_tree();
    assert!(app.popovers.top().is_none());
    assert_eq!(app.focused_node(), Some(trigger));
    assert_eq!(app.focus_order(), [trigger]);
}

#[test]
fn a_composing_combobox_filters_once_at_the_end() {
    for confirmed in [true, false] {
        let mut f = Fixture::new();
        f.tab();
        f.key(KeyCode::ArrowDown);
        f.compose();
        let held = |f: &Fixture| {
            let core = f.app.core().unwrap().borrow();
            core.tree().held_text(f.editor).is_some()
        };
        for _ in 0..3 {
            f.app.rebuild_scene_from_tree();
        }
        assert!(!held(&f), "no old query waits for the end");
        assert!(f.app.preedit.is_some());
        assert_eq!(f.state().model.query(), "");
        if confirmed {
            assert!(f.app.apply_text_field_ime(Ime::Commit("桃".into())));
        } else {
            assert!(f.app.apply_text_field_ime(Ime::Commit(String::new())));
        }
        f.app.rebuild_scene_from_tree();
        let query = if confirmed { "桃" } else { "" };
        assert_eq!(f.state().model.query(), query);
        // The open list's editor shows the query.
        assert_eq!(f.field().value, query);
    }
}

#[test]
fn a_held_text_shown_by_a_cancel_is_not_taken_for_typing() {
    for drawn_before_typing in [true, false] {
        let mut f = Fixture::new();
        f.tab();
        f.compose();
        f.app
            .core()
            .unwrap()
            .borrow_mut()
            .tree_mut()
            .set_text_field_value(f.editor, "Zed", 3, None);
        assert!(f.app.apply_text_field_ime(Ime::Commit(String::new())));
        if drawn_before_typing {
            for _ in 0..2 {
                f.app.rebuild_scene_from_tree();
                assert!(!f.state().model.is_open());
                assert_eq!(f.state().model.query(), "");
                assert_eq!(f.field().value, "Banana");
            }
        }
        f.input("A");
        assert!(f.state().model.is_open());
        assert!(f.state().model.query().ends_with('A'));
    }
}

#[test]
fn focus_leaving_a_composing_combobox_shows_its_value_in_the_same_frame() {
    let mut f = Fixture::new();
    f.tab();
    f.input("A");
    f.compose();
    f.tab();
    assert!(f.app.preedit.is_none());
    assert_eq!(f.field().value, "Banana");
    assert!(!f.state().model.is_open());
}

#[test]
fn a_composing_combobox_that_loses_its_editor_closes_in_the_same_frame() {
    let mut f = Fixture::new();
    f.tab();
    f.key(KeyCode::ArrowDown);
    f.compose();
    {
        let mut core = f.app.core().unwrap().borrow_mut();
        let tree = core.tree_mut();
        let NodeKind::Custom { props, .. } = &tree.get(f.id).unwrap().kind else {
            panic!()
        };
        let mut props = props.clone();
        props["disabled"] = true.into();
        tree.set_custom_props(f.id, &props);
    }
    f.app.rebuild_scene_from_tree();
    assert!(f.app.preedit.is_none());
    assert!(!f.state().model.is_open());
    assert_eq!(f.field().value, "Banana");
}
