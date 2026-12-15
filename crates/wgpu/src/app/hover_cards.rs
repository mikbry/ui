//! One non-modal preview owns its trigger and painted surface. Keep
//! pending entry/exit separate from the last frame's hit geometry.
use super::WgpuApp;
use crate::types::Point;
use crate::walker::{hover_card::anchor, HitTestEntry};
use mikui_core::components::hover_card::{self, Interaction};
use mikui_core::overlay::{DismissOn, OverlayEntry, OverlayStack};
use mikui_runtime::{AppTree, NodeId};
use std::time::Instant;

#[derive(Default)]
pub(super) struct HoverCards {
    owner: Option<(NodeId, Interaction<Instant>)>,
    sources: [Option<NodeId>; 2],
    overlays: OverlayStack,
}

impl HoverCards {
    pub(super) fn reconcile(&mut self, tree: &mut AppTree, hits: &[HitTestEntry]) {
        if self
            .owner
            .as_ref()
            .is_some_and(|(id, _)| !hover_card::enabled(tree, *id))
        {
            self.owner = None;
        }
        // A scrolled-out or removed trigger loses ownership in this frame,
        // even before the next timer tick.
        self.overlays = OverlayStack::default();
        for id in hover_card::all_trigger_ids(tree) {
            if !hover_card::is_hover_card_open(tree, id) {
                continue;
            }
            let surface = hover_card::content_id_of(tree, id);
            if let Some(hit) = hits.iter().find(|h| Some(h.node) == surface) {
                self.overlays.push(OverlayEntry {
                    node: hit.node,
                    rect: crate::input_router::to_core_rect(hit.rect),
                    owned: vec![id, hit.node],
                    trigger: Some(id),
                    dismiss: DismissOn {
                        escape: true,
                        outside_press: true,
                        focus_loss: false,
                    },
                    modal: false,
                });
            } else {
                self.dismiss(tree, id);
            }
        }
    }

    fn dismiss(&mut self, tree: &mut AppTree, id: NodeId) -> bool {
        if let Some((_, timer)) = self.owner.as_mut().filter(|(owner, _)| *owner == id) {
            timer.dismiss(tree, id)
        } else {
            hover_card::close_hover_card(tree, id)
        }
    }

    pub(super) fn owns_escape(&self) -> bool {
        self.overlays.escape_target().is_some()
            || self.owner.as_ref().is_some_and(|(_, timer)| timer.active())
    }
}

impl WgpuApp {
    /// Pointer and focus can be on different triggers. The most recent
    /// ingress wins, and an old, stationary source cannot steal it back.
    pub(super) fn update_hover_cards(&mut self, now: Instant) -> (bool, Option<Instant>) {
        let Some(core) = &self.core else {
            return (false, None);
        };
        let pointer = self.page_hover(self.cursor_scale_factor());
        let mut core = core.borrow_mut();
        let tree = core.tree_mut();
        let cards = &mut self.hover_cards;
        let sources = [
            pointer.and_then(|id| hover_card::trigger_for(tree, id)),
            self.focused_node
                .filter(|&id| hover_card::enabled(tree, id)),
        ];
        let ingress = sources
            .iter()
            .zip(cards.sources)
            .find_map(|(&current, previous)| current.filter(|_| current != previous));
        cards.sources = sources;
        let mut changed = false;
        if let Some(new) = ingress {
            if let Some((old, _)) = &cards.owner {
                if *old != new {
                    changed |= hover_card::close_hover_card(tree, *old);
                    cards.owner = None;
                }
            }
            cards
                .owner
                .get_or_insert_with(|| (new, Interaction::new(now)));
        }
        let Some((id, timer)) = &mut cards.owner else {
            return (changed, None);
        };
        let id = *id;
        let active = sources.contains(&Some(id));
        if !hover_card::enabled(tree, id)
            || tree.is_hidden_at_viewport(id, self.scene.viewport.width)
            || anchor(&self.hit_tests, id, self.scene.viewport).is_none()
        {
            changed |= hover_card::close_hover_card(tree, id);
            cards.owner = None;
            return (changed, None);
        }
        let (dirty, remaining) = timer.update(tree, id, active, now);
        if !active && remaining.is_none() {
            cards.owner = None;
        }
        (
            dirty || changed,
            remaining.and_then(|duration| now.checked_add(duration)),
        )
    }

    pub(super) fn hover_card_surface_at(&self, cursor: Point) -> bool {
        self.hover_cards.overlays.top_node().is_some_and(|node| {
            crate::pointer::hit_entry(&self.hit_tests, cursor).is_some_and(|hit| hit.node == node)
        })
    }

    pub(super) fn dismiss_hover_card_outside(&mut self, cursor: Point) -> bool {
        let hit = crate::pointer::hit_test(&self.hit_tests, cursor).map(|h| h.node);
        let stack = &self.hover_cards.overlays;
        let outside = if stack.is_empty() {
            self.hover_cards
                .owner
                .as_ref()
                .is_some_and(|(id, _)| Some(*id) != hit)
        } else {
            stack.outside_press_dismisses(mikui_core::geometry::Point::new(cursor.x, cursor.y), hit)
        };
        outside && self.close_all_open_hover_cards()
    }

    /// Escape and outside presses also cancel an opening delay.
    pub(super) fn close_all_open_hover_cards(&mut self) -> bool {
        let Some(core) = &self.core else { return false };
        let mut core = core.borrow_mut();
        let tree = core.tree_mut();
        let owner = self
            .hover_cards
            .owner
            .as_ref()
            .map(|(id, _)| *id)
            .or_else(|| {
                self.hover_cards
                    .overlays
                    .top()
                    .and_then(|entry| entry.trigger)
            });
        owner.is_some_and(|id| self.hover_cards.dismiss(tree, id))
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::{types::Rect, WgpuRendererRegistry};
    use mikui_core::components::{Button, HoverCard, Mikui, TextField};
    use std::time::Duration;

    fn over(app: &mut WgpuApp, rect: Rect) {
        let scale = app.cursor_scale_factor();
        let point = rect.center();
        app.pointer
            .update_cursor_raw(point.x as f64 * scale, point.y as f64 * scale);
    }

    fn rect(app: &WgpuApp, id: NodeId) -> Rect {
        app.hit_tests.iter().find(|h| h.node == id).unwrap().rect
    }

    #[cfg(not(target_arch = "wasm32"))]
    #[test]
    fn window_blur_dismisses_the_focused_hover_card_until_focus_leaves() {
        let core = Mikui::new().child(HoverCard::new("Preview").open_delay(Duration::ZERO));
        let id = hover_card::all_trigger_ids(core.tree())[0];
        let mut app = WgpuApp::with_app_tree(core, WgpuRendererRegistry::with_defaults());
        assert!(app.update_frame());
        app.focused_node = Some(id);
        assert!(app.update_hover_cards(Instant::now()).0);
        assert!(app.cancel_window_input());
        assert!(!hover_card::is_hover_card_open(
            app.core.as_ref().unwrap().borrow().tree(),
            id
        ));
        assert_eq!(app.update_hover_cards(Instant::now()), (false, None));
    }

    #[test]
    fn overlay_owns_pointer_without_moving_layout_or_editor_focus() {
        let core = Mikui::new()
            .child(TextField::new("editor"))
            .child(
                HoverCard::new("Preview")
                    .content("Details")
                    .open_delay(Duration::ZERO),
            )
            .child(Button::new("Covered").on_press(|| panic!("click leaked")));
        let id = hover_card::all_trigger_ids(core.tree())[0];
        let panel = hover_card::content_id_of(core.tree(), id).unwrap();
        let mut app = WgpuApp::with_app_tree(core, WgpuRendererRegistry::with_defaults());
        app.set_surface_size(200, 280, 1.);
        app.update_frame();
        let order = app.focus_order();
        let editor = order[0];
        let covered = order[2];
        let before = rect(&app, covered);
        assert!(app.apply_tab_press(false));
        let trigger = rect(&app, id);
        over(&mut app, trigger);
        let now = Instant::now();
        assert!(app.update_hover_cards(now).0);
        app.rebuild_scene_from_tree();
        assert_eq!(rect(&app, covered), before);
        assert_eq!(app.focus_order(), order);
        let surface = rect(&app, panel);
        assert_eq!(surface.size.width, 200.);
        assert_eq!(surface.origin.y, trigger.height_end() + 4.);
        assert_eq!(
            crate::pointer::hit_test(&app.hit_tests, before.center())
                .unwrap()
                .node,
            panel
        );
        over(&mut app, surface);
        assert_eq!(
            app.update_hover_cards(now + Duration::from_secs(2)),
            (false, None)
        );
        app.handle_mouse_press(before.center(), now);
        app.handle_mouse_release(before.center());
        assert_eq!(app.focused_node, Some(editor));
        assert!(app.apply_escape_press());
        assert_eq!(app.focused_node, Some(editor));
        assert_eq!(
            app.core
                .as_ref()
                .unwrap()
                .borrow()
                .tree()
                .focused_text_field(),
            Some(editor)
        );
        app.rebuild_scene_from_tree();
        assert!(!app.hit_tests.iter().any(|h| h.node == panel));
    }

    #[test]
    fn combobox_above_preview_owns_wheel_and_commits_once() {
        use mikui_core::components::Combobox;
        use std::{cell::RefCell, rc::Rc};
        use winit::event::MouseScrollDelta;

        let choices = Rc::new(RefCell::new(Vec::new()));
        let log = Rc::clone(&choices);
        let mut combo = Combobox::new("Number").on_select(move |i| log.borrow_mut().push(i));
        for i in 0..8 {
            combo = combo.item(i.to_string());
        }
        let core = Mikui::new().child(combo).child(
            HoverCard::new("Preview")
                .content("Details")
                .open_delay(Duration::ZERO),
        );
        let trigger = hover_card::all_trigger_ids(core.tree())[0];
        let panel = hover_card::content_id_of(core.tree(), trigger).unwrap();
        let mut app = WgpuApp::with_app_tree(core, WgpuRendererRegistry::with_defaults());
        app.set_surface_size(320, 400, 1.);
        app.update_frame();
        let editor = app.focus_order()[0];
        assert!(app.apply_tab_press(false));
        app.rebuild_scene_from_tree();
        let link = rect(&app, trigger);
        over(&mut app, link);
        let now = Instant::now();
        assert!(app.update_hover_cards(now).0);
        assert!(app.open_combobox(editor));
        app.rebuild_scene_from_tree();

        // The second visible row overlaps the still-open preview.
        let mut row = rect(&app, app.comboboxes.overlay.top_node().unwrap())
            .inset(app.theme.panel_compact().padding);
        row.size.height = crate::components::menu_row_height(&app.theme);
        row.origin.y += row.size.height;
        let overlap = row.intersect(rect(&app, panel));
        assert!(overlap.size.width > 0. && overlap.size.height > 0.);
        over(&mut app, overlap);
        assert!(app.apply_wheel_to_scroll_area(MouseScrollDelta::LineDelta(0., -100.)));
        app.rebuild_scene_from_tree();
        assert!(app.handle_mouse_press(overlap.center(), now));
        app.rebuild_scene_from_tree();
        assert!(!app.hit_tests.iter().any(|hit| hit.node == panel));
        assert!(choices.borrow().is_empty());
        assert!(app.handle_mouse_release(overlap.center()));
        assert_eq!(*choices.borrow(), [3]);
        assert_eq!(app.focused_node, Some(editor));
    }

    #[test]
    fn clipped_anchor_retires_even_when_keyboard_focus_remains() {
        use mikui_core::components::{ScrollArea, Text, View};
        let core = Mikui::new().child(
            ScrollArea::new().class("h-16").child(
                View::new()
                    .child(
                        HoverCard::new("Link")
                            .content("Preview")
                            .open_delay(Duration::ZERO),
                    )
                    .child(Text::new("First"))
                    .child(Text::new("Second"))
                    .child(Text::new("Third"))
                    .child(Text::new("Fourth")),
            ),
        );
        let id = hover_card::all_trigger_ids(core.tree())[0];
        let mut app = WgpuApp::with_app_tree(core, WgpuRendererRegistry::with_defaults());
        app.update_frame();
        let scroll = app.scroll_area_ids()[0];
        assert!(app.focus_node(id));
        assert!(app.update_hover_cards(Instant::now()).0);
        app.rebuild_scene_from_tree();
        assert!(app.hover_cards.overlays.top_rect().unwrap().bottom() > 64.);
        assert!(app.scroll_area_by(scroll, 1000.));
        assert!(app.hover_cards.overlays.is_empty());
        assert!(!hover_card::is_hover_card_open(
            app.core.as_ref().unwrap().borrow().tree(),
            id
        ));
        assert_eq!(app.update_hover_cards(Instant::now()), (false, None));
    }

    #[test]
    fn tab_switches_owner_and_hidden_trigger_cannot_reopen() {
        let card = |label| {
            HoverCard::new(label)
                .content("Details")
                .open_delay(Duration::ZERO)
        };
        let core = Mikui::new()
            .child(card("One"))
            .child(card("Disabled").disabled(true))
            .child(card("Two"));
        let ids = hover_card::all_trigger_ids(core.tree());
        let mut app = WgpuApp::with_app_tree(core, WgpuRendererRegistry::with_defaults());
        app.update_frame();
        assert_eq!(app.focus_order(), vec![ids[0], ids[2]]);
        for id in [ids[0], ids[2]] {
            assert!(app.apply_tab_press(false));
            assert!(app.update_hover_cards(Instant::now()).0);
            app.rebuild_scene_from_tree();
            let core = app.core.as_ref().unwrap().borrow();
            for &other in &ids {
                assert_eq!(
                    hover_card::is_hover_card_open(core.tree(), other),
                    other == id
                );
            }
        }
        let core = app.core.as_ref().unwrap().clone();
        let wrapper = core.borrow().tree().get(ids[2]).unwrap().parent.unwrap();
        core.borrow_mut()
            .tree_mut()
            .set_class(wrapper, "hidden")
            .unwrap();
        app.update_frame();
        assert!(!hover_card::is_hover_card_open(
            core.borrow().tree(),
            ids[2]
        ));
        assert!(app.hover_cards.overlays.is_empty());
        core.borrow_mut().tree_mut().remove_node(wrapper);
        app.update_frame();
        assert!(app.hover_cards.owner.is_none());
    }
}
