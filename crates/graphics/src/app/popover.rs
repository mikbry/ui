use super::WgpuApp;
use crate::{pointer::hit_entry, types::Point};
use mikui_core::components::popover::Parts;
use mikui_core::geometry as geo;
use mikui_runtime::NodeId;

impl WgpuApp {
    pub(super) fn activate_popover(&mut self, id: NodeId) -> bool {
        let Some(core) = &self.core else { return false };
        let Some(parts) = Parts::for_trigger(core.borrow().tree(), id) else {
            return false;
        };
        if self.popovers.top() == Some(parts) {
            return self.close_popover();
        }
        let core = std::rc::Rc::clone(core);
        self.dismiss_popovers_for_focus(id);
        self.popovers.open(core.borrow().tree(), parts);
        self.rebuild_scene_from_tree();
        let first = self
            .focus_order()
            .into_iter()
            .find(|&node| parts.contains(core.borrow().tree(), node));
        if let Some(first) = first {
            self.focus_tab_stop(first);
        } else {
            // A read-only panel keeps its trigger as the Escape/Tab target.
            self.blur_focused_text_field();
            self.set_focused_node(Some(id));
        }
        true
    }

    pub(super) fn close_popover(&mut self) -> bool {
        let Some(trigger) = self.popovers.close() else {
            return false;
        };
        self.cancel_pending_gestures();
        self.focus_node(trigger);
        true
    }

    pub(super) fn sync_popover_bounds(&mut self) {
        while let Some(parts) = self.popovers.top() {
            if let Some(layout) = self.layouts.iter().find(|l| l.node == parts.body) {
                let rect = layout.rect;
                self.popovers.set_bounds(geo::Rect::new(
                    geo::Point::new(rect.origin.x, rect.origin.y),
                    geo::Size::new(rect.size.width, rect.size.height),
                ));
                break;
            }
            // A scrolled-away trigger has no interactive panel this frame.
            self.popovers.close();
            self.cancel_pending_gestures();
            self.blur_focused_text_field();
            self.sync_native_text_field_ime();
            self.set_focused_node(None);
        }
    }

    pub(super) fn popover_outside(&self, cursor: Point) -> bool {
        self.popovers.top().is_some()
            && !self.has_open_alert_dialog()
            && !self.menubars.is_open(self.interaction.focused_node)
            && self.popovers.outside(
                geo::Point::new(cursor.x, cursor.y),
                hit_entry(&self.hit_tests, cursor).map(|hit| hit.node),
            )
    }

    pub(super) fn dismiss_popovers_for_focus(&mut self, node: NodeId) {
        let Some(core) = &self.core else { return };
        while self
            .popovers
            .top()
            .is_some_and(|p| !p.contains(core.borrow().tree(), node))
        {
            self.popovers.close();
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::platform::{KeyCode, PhysicalKey};
    use crate::{Size, WgpuRendererRegistry};
    use mikui_core::components::{Button, Checkbox, Mikui, Popover, TextField};

    fn activate(app: &mut WgpuApp, code: KeyCode) {
        for pressed in [true, false] {
            assert!(app
                .route_activation_key(PhysicalKey::Code(code), pressed, false, false)
                .is_some());
        }
        app.rebuild_scene_from_tree();
    }

    #[test]
    fn panel_button_owns_a_press_over_a_live_page_thumb() {
        use mikui_core::components::{ScrollArea, Text, View};
        use std::{cell::Cell, rc::Rc, time::Instant};

        let calls = Rc::new(Cell::new(0));
        let clicked = calls.clone();
        let mut content = View::new().child(
            Popover::new("Show", "Settings").child(
                Button::new("Apply all pending changes to document")
                    .on_press(move || clicked.set(clicked.get() + 1)),
            ),
        );
        for _ in 0..15 {
            content = content.child(Text::new("Page content"));
        }
        let core = Mikui::new().child(ScrollArea::new().class("w-48 h-64").child(content));
        let mut app = WgpuApp::with_app_tree(core, WgpuRendererRegistry::with_defaults());
        app.resize_scene_viewport(Size::new(400.0, 360.0));
        let page = app.scroll_area_ids()[0];
        let trigger = app.focus_order()[1];
        assert!(app.activate_popover(trigger));
        let button = app.focused_node().unwrap();
        let hit = app.hit_tests.iter().find(|h| h.node == button).unwrap();
        let viewport = app.scroll_viewports[&page];
        let state = crate::scroll::ScrollState::new(
            app.scroll_content_lens[&page],
            viewport.rect.size.height,
        );
        assert!(state.is_scrollable());
        let thumb = crate::components::scroll_area_regions(
            viewport.rect,
            crate::walker::SCROLLBAR_TRACK_WIDTH_PX,
            viewport.corner_radius,
            &state,
            app.theme.scrollbar().min_thumb_len,
        )
        .thumb_rect;
        let point = thumb.intersect(hit.rect).center();
        assert!(
            crate::types::rect_contains(thumb, point)
                && crate::types::rect_contains(hit.rect, point),
            "{thumb:?} {:?}",
            hit.rect
        );
        assert_eq!(hit_entry(&app.hit_tests, point).unwrap().node, button);
        app.handle_mouse_press(point, Instant::now());
        assert!(app.scroll_drag.is_none());
        assert!(app.handle_mouse_release(point));
        assert_eq!(calls.get(), 1);
        assert!(app.close_popover());
        app.rebuild_scene_from_tree();
        app.handle_mouse_press(point, Instant::now());
        assert_eq!(app.scroll_drag.as_ref().unwrap().0, page);
        assert!(app.update_scroll_thumb_drag(Point::new(point.x, point.y + 10.0)));
        app.handle_mouse_release(point);
        assert!(app.scroll_offsets[&page] > 0.0);
        assert_eq!(calls.get(), 1);
    }

    #[test]
    fn escape_closes_the_popover_around_a_select_that_a_view_disabled() {
        use mikui_core::components::{Select, SelectOption};

        let view = |disabled| {
            let select =
                Select::native("Letter").item(SelectOption::new("a", "A").disabled(disabled));
            Mikui::new().child(Popover::new("Show", "Options").child(select))
        };
        let mut app = WgpuApp::with_app_tree(view(false), WgpuRendererRegistry::with_defaults());
        app.resize_scene_viewport(Size::new(360.0, 320.0));
        assert!(app.apply_tab_press(false));
        activate(&mut app, KeyCode::Enter);
        let id = app.focused_node().unwrap();
        assert!(app.apply_custom_control_key_down(PhysicalKey::Code(KeyCode::Enter), false));
        assert!(app.select_is_open(id));
        assert!(app.popovers.top().is_some());

        let (next, _) = view(true).into_parts();
        let mut retired = mikui_runtime::tree::Retired::default();
        {
            let mut core = app.core().unwrap().borrow_mut();
            let tree = core.tree_mut();
            let (root, next_root) = (tree.root(), next.root());
            mikui_runtime::reconcile::reconcile(tree, root, next, next_root, &mut retired).unwrap();
        }
        app.rebuild_scene_from_tree();
        assert!(!app.select_is_open(id));
        // The key still reaches the Select first.
        assert_eq!(app.focused_node(), Some(id));

        assert!(app.apply_escape_press());
        assert!(!app.popovers.top().is_some());
    }

    #[test]
    fn short_panel_reveals_the_highlight_and_commits_that_option_once() {
        use crate::components::{SELECT_OPTION_ROW_HEIGHT_PX, SELECT_TRIGGER_HEIGHT_PX};
        use mikui_core::components::Select;
        use std::{cell::RefCell, rc::Rc};

        let calls = Rc::new(RefCell::new(Vec::new()));
        let changed = calls.clone();
        let mut select = Select::new().on_change(move |i| changed.borrow_mut().push(i));
        for label in ["A", "B", "C", "D", "E", "F", "G", "H"] {
            select = select.option(label);
        }
        let core = Mikui::new().child(Popover::new("Show", "Options").child(select));
        let mut app = WgpuApp::with_app_tree(core, WgpuRendererRegistry::with_defaults());
        app.resize_scene_viewport(Size::new(360.0, 144.0));
        assert!(app.apply_tab_press(false));
        activate(&mut app, KeyCode::Enter);
        let id = app.focused_node().unwrap();
        for (step, index) in (0..8).chain([6, 5]).enumerate() {
            let code = if step >= 8 {
                KeyCode::ArrowUp
            } else {
                KeyCode::ArrowDown
            };
            assert!(app.apply_custom_control_key_down(PhysicalKey::Code(code), false));
            let hit = app.hit_tests.iter().find(|h| h.node == id).unwrap();
            let clip = hit.clip_rect.unwrap();
            let mut row = hit.rect;
            row.origin.y += SELECT_TRIGGER_HEIGHT_PX + index as f32 * SELECT_OPTION_ROW_HEIGHT_PX;
            row.size.height = SELECT_OPTION_ROW_HEIGHT_PX;
            assert_eq!(
                row.intersect(clip),
                row,
                "option {index} clipped by {clip:?}"
            );
            assert!(app
                .scene()
                .primitives
                .iter()
                .any(|p| matches!(p, crate::Primitive::Quad(q)
                if q.rect == row && q.fill == app.theme.select_list().option_highlighted_fill)));
            assert!(calls.borrow().is_empty());
        }
        assert!(app.apply_custom_control_key_down(PhysicalKey::Code(KeyCode::Enter), false));
        assert!(!app.select_is_open(id));
        assert_eq!(*calls.borrow(), [5]);
        let core = app.core().unwrap().borrow();
        let mikui_runtime::NodeKind::Custom { props, .. } = &core.tree().get(id).unwrap().kind
        else {
            panic!("expected Select");
        };
        let selected = props["selected"].as_u64().unwrap() as usize;
        assert_eq!(props["options"][selected], "F");
        assert_eq!(app.focused_node(), Some(id));
        let hit = app.hit_tests.iter().find(|h| h.node == id).unwrap();
        assert_eq!(hit.rect.intersect(hit.clip_rect.unwrap()), hit.rect);
    }

    #[test]
    fn disabling_a_trigger_retires_focus_and_ime_without_unmounting_the_field() {
        use crate::platform::Ime;

        let core =
            Mikui::new().child(Popover::new("Show", "Settings").child(TextField::new("abc")));
        let mut app = WgpuApp::with_app_tree(core, WgpuRendererRegistry::with_defaults());
        app.rebuild_scene_from_tree();
        assert!(app.apply_tab_press(false));
        let trigger = app.focused_node().unwrap();
        activate(&mut app, KeyCode::Enter);
        let field = app.text_field_ime_target().unwrap().0;
        app.ime_target = Some(field);
        app.apply_text_field_ime(Ime::Enabled);
        assert!(app.apply_text_field_ime(Ime::Preedit("X".into(), Some((1, 1)))));
        let core = app.core().unwrap().clone();
        core.borrow_mut()
            .tree_mut()
            .set_button_state(trigger, "Show", true);
        assert!(app.update_frame());
        assert!(app.popovers.top().is_none());
        assert!(app.focused_node().is_none());
        assert!(core.borrow().tree().focused_text_field().is_none());
        assert!(app.preedit.is_none());
        assert!(!app.apply_text_field_ime(Ime::Commit("X".into())));
        core.borrow_mut()
            .tree_mut()
            .set_button_state(trigger, "Show", false);
        assert!(app.update_frame());
        assert!(app.focus_node(trigger));
        activate(&mut app, KeyCode::Space);
        assert_eq!(app.text_field_ime_target().unwrap().0, field);
        assert!(matches!(&core.borrow().tree().get(field).unwrap().kind,
            mikui_runtime::NodeKind::TextField(props) if props.value == "abc"));
    }

    #[test]
    fn ordinary_controls_nested_escape_outside_and_replacement() {
        let core = Mikui::new()
            .child(
                Popover::new("Show", "Settings")
                    .child(Button::new("Disabled").disabled(true))
                    .child(TextField::new("Width"))
                    .child(Checkbox::new())
                    .child(Popover::new("More", "Details").child(TextField::new("Height"))),
            )
            .child(Button::new("After").on_press(|| {}));
        let mut app = WgpuApp::with_app_tree(core, WgpuRendererRegistry::with_defaults());
        app.resize_scene_viewport(Size::new(240.0, 320.0));
        let closed = app.focus_order();
        assert_eq!(closed.len(), 2);
        let point = app
            .hit_tests
            .iter()
            .find(|h| h.node == closed[0])
            .unwrap()
            .rect
            .center();
        app.handle_mouse_press(point, std::time::Instant::now());
        assert!(app.handle_mouse_release(point));
        app.rebuild_scene_from_tree();
        let open = app.focus_order();
        assert_eq!(open.len(), 5);
        assert_eq!(app.focused_node(), Some(open[1]));
        let body = app.popovers.top().unwrap().body;
        let rect = app.layouts.iter().find(|l| l.node == body).unwrap().rect;
        assert!(rect.origin.x >= 0.0 && rect.size.width <= 240.0 && rect.height_end() <= 320.0);
        assert!(app.apply_tab_press(false));
        assert_eq!(app.focused_node(), Some(open[2]));
        assert!(app.apply_tab_press(false));
        activate(&mut app, KeyCode::Enter);
        assert_eq!(app.popovers.panels().count(), 2);
        assert!(app.apply_escape_press());
        app.rebuild_scene_from_tree();
        assert_eq!(app.focused_node(), Some(open[3]));
        assert_eq!(app.popovers.panels().count(), 1);
        let outside = Point::new(239.0, 319.0);
        assert!(app.handle_mouse_press(outside, std::time::Instant::now()));
        app.handle_mouse_release(outside);
        app.rebuild_scene_from_tree();
        assert_eq!(app.focus_order(), closed);
        assert_eq!(app.focused_node(), Some(closed[0]));
        activate(&mut app, KeyCode::Space);
        assert_eq!(app.focused_node(), Some(open[1]));
        let new_tree = Mikui::new().child(Popover::new("Show", "New").child(TextField::new("New")));
        *app.core().unwrap().borrow_mut() = new_tree;
        app.rebuild_scene_from_tree();
        assert!(app.popovers.top().is_none());
        assert_eq!(app.focus_order().len(), 1);
    }
}
