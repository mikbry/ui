//! One non-modal preview owns its trigger and painted surface. Keep
//! pending entry/exit separate from the last frame's hit geometry.
use super::WgpuApp;
use crate::types::Point;
use crate::walker::{
    hover_card::{anchor_in_viewport, viewport_hit_entry},
    HitTestEntry,
};
use mikui_core::components::hover_card::{self, Interaction};
use mikui_core::overlay::{DismissOn, OverlayEntry, OverlayStack};
use mikui_runtime::{AppTree, NodeId};
use std::time::Instant;

#[derive(Default)]
pub(super) struct HoverCards {
    owner: Option<(NodeId, Interaction<Instant>)>,
    sources: [Option<NodeId>; 2],
    /// The trigger that a finger focused, until Tab is pressed.
    by_finger: Option<NodeId>,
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
    /// A finger gave the focus that there is now. It does not hover, so that
    /// focus opens no card.
    #[cfg(native_shell)]
    pub(super) fn focused_by_finger(&mut self) {
        let Some(core) = &self.core else { return };
        let core = core.borrow();
        let focused = self
            .interaction
            .focused_node
            .filter(|&id| hover_card::enabled(core.tree(), id));
        self.hover_cards.sources[1] = focused;
        self.hover_cards.by_finger = focused;
    }

    /// Tab can come back to the trigger that a finger focused, as the only stop
    /// of the window. The focus is of the keyboard then, and opens the card.
    pub(super) fn hover_card_focused_by_tab(&mut self) {
        let by_finger = self.hover_cards.by_finger.take();
        if by_finger.is_some() && by_finger == self.interaction.focused_node {
            self.hover_cards.sources[1] = None;
        }
    }

    /// Pointer and focus can be on different triggers. The most recent
    /// ingress wins, and an old, stationary source cannot steal it back.
    pub(super) fn update_hover_cards(&mut self, now: Instant) -> (bool, Option<Instant>) {
        if self.core.is_none() {
            return (false, None);
        }
        if self.has_open_alert_dialog() {
            return (self.retire_hover_cards_for_modal(), None);
        }
        let Some(core) = &self.core else {
            return (false, None);
        };
        let scale = self.cursor_scale_factor();
        let viewport = self.scene.viewport;
        let mut core = core.borrow_mut();
        let tree = core.tree_mut();
        // Pointer ingress follows painted priority in viewport space: the topmost admitting entry decides, so a front normal or
        // inert entry hides a trigger beneath it, and a transformed trigger is hovered only where it is painted.
        let pointer_trigger = self
            .pointer
            .present_cursor(scale)
            .filter(|_| !self.over_toast())
            .and_then(|cursor| {
                viewport_hit_entry(
                    tree,
                    &self.hit_tests,
                    &self.layouts,
                    &self.scroll_viewports,
                    viewport,
                    cursor,
                )
            })
            .filter(|entry| !entry.disabled)
            .and_then(|entry| hover_card::trigger_for(tree, entry.node));
        // As for the page's hover, a drag that selects text enters nothing.
        let dragging = self.dragging_text();
        let cards = &mut self.hover_cards;
        let pointer_trigger = if dragging {
            cards.sources[0]
        } else {
            pointer_trigger
        };
        let sources = [
            pointer_trigger,
            self.interaction
                .focused_node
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
            || anchor_in_viewport(
                tree,
                &self.hit_tests,
                &self.layouts,
                &self.scroll_viewports,
                id,
                viewport,
            )
            .is_none()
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

    /// An `AlertDialog` owns input: retire every pending or visible background preview so a painted card can neither cover Cancel
    /// or Action nor be opened again until the modal closes. Returns whether any visible state changed.
    pub(super) fn retire_hover_cards_for_modal(&mut self) -> bool {
        let Some(core) = &self.core else { return false };
        let mut core = core.borrow_mut();
        let tree = core.tree_mut();
        let mut changed = false;
        for id in hover_card::all_trigger_ids(tree) {
            changed |= hover_card::close_hover_card(tree, id);
        }
        let cards = &mut self.hover_cards;
        changed |= cards.owner.take().is_some() || !cards.overlays.is_empty();
        cards.sources = [None; 2];
        cards.overlays = OverlayStack::default();
        drop(core);
        #[cfg(not(target_arch = "wasm32"))]
        {
            changed |= self.cancel_previews();
        }
        changed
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
        use crate::platform::MouseScrollDelta;
        use mikui_core::components::Combobox;
        use std::{cell::RefCell, rc::Rc};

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

    fn alert_trigger(app: &WgpuApp) -> NodeId {
        use mikui_core::components::alert_dialog;
        let core = app.core.as_ref().unwrap().borrow();
        let tree = core.tree();
        app.hit_tests
            .iter()
            .map(|h| h.node)
            .find(|&id| {
                alert_dialog::trigger_for(tree, id) == Some(id)
                    && !alert_dialog::is_alert_dialog_open(tree, id)
            })
            .expect("the AlertDialog trigger is hit-testable")
    }

    /// Finding: a preview pending or visible above an `AlertDialog` must be retired and may not reopen, and Cancel and Action stay
    /// clickable. Native, not run in this checkout; needs `cargo test -p mikui-graphics hover_cards`.
    #[cfg(not(target_arch = "wasm32"))]
    #[test]
    fn alert_dialog_retires_pending_and_visible_previews_and_both_actions_click() {
        use mikui_core::components::{alert_dialog, AlertDialog};
        for (delay, visible) in [(Duration::from_secs(60), false), (Duration::ZERO, true)] {
            let core = Mikui::new()
                .child(
                    HoverCard::new("Preview")
                        .content("Details")
                        .open_delay(delay),
                )
                .child(AlertDialog::new("Delete"));
            let preview = hover_card::all_trigger_ids(core.tree())[0];
            let panel = hover_card::content_id_of(core.tree(), preview).unwrap();
            let mut app = WgpuApp::with_app_tree(core, WgpuRendererRegistry::with_defaults());
            app.set_surface_size(240, 320, 1.);
            app.update_frame();
            let trigger = rect(&app, preview);
            over(&mut app, trigger);
            let now = Instant::now();
            app.update_hover_cards(now);
            app.rebuild_scene_from_tree();
            let core = app.core.as_ref().unwrap().clone();
            assert_eq!(
                hover_card::is_hover_card_open(core.borrow().tree(), preview),
                visible
            );
            assert!(app.hover_cards.owner.is_some());

            let dialog = alert_trigger(&app);
            assert!(app.open_alert_dialog_if_trigger(dialog));
            assert!(
                app.hover_cards.owner.is_none(),
                "the pending preview is retired"
            );
            assert!(app.hover_cards.overlays.is_empty());
            assert!(!hover_card::is_hover_card_open(
                core.borrow().tree(),
                preview
            ));
            // The pointer is still over the trigger, yet the modal owns input: nothing reopens.
            app.update_hover_cards(now + Duration::from_secs(120));
            app.rebuild_scene_from_tree();
            assert!(!hover_card::is_hover_card_open(
                core.borrow().tree(),
                preview
            ));
            assert!(!app.hit_tests.iter().any(|h| h.node == panel));

            for label_is_action in [false, true] {
                let (cancel, action) = {
                    let core = core.borrow();
                    (
                        alert_dialog::cancel_button_id(core.tree(), dialog).unwrap(),
                        alert_dialog::action_button_id(core.tree(), dialog).unwrap(),
                    )
                };
                let button = if label_is_action { action } else { cancel };
                let at = rect(&app, button).center();
                assert!(
                    crate::pointer::hit_test(&app.hit_tests, at).is_some_and(|h| h.node == button)
                );
                app.handle_mouse_press(at, now);
                app.handle_mouse_release(at);
                assert!(!alert_dialog::is_alert_dialog_open(
                    core.borrow().tree(),
                    dialog
                ));
                if !label_is_action {
                    assert!(app.open_alert_dialog_if_trigger(dialog));
                    app.rebuild_scene_from_tree();
                }
            }
        }
    }

    /// Finding: a transformed trigger inside nested ScrollAreas anchors and hovers in viewport space. Native; not run here.
    #[cfg(not(target_arch = "wasm32"))]
    #[test]
    fn transformed_trigger_in_nested_scroll_areas_is_hovered_and_anchored_where_painted() {
        use crate::types::rect_contains;
        use mikui_core::components::{ScrollArea, Text, View};
        let core = Mikui::new().child(
            ScrollArea::new().class("h-40").child(
                View::new().child(
                    ScrollArea::new().class("h-32").child(
                        View::new()
                            .child(
                                HoverCard::new("Link")
                                    .content("Preview")
                                    .open_delay(Duration::ZERO),
                            )
                            .child(Text::new("First"))
                            .child(Text::new("Second")),
                    ),
                ),
            ),
        );
        let id = hover_card::all_trigger_ids(core.tree())[0];
        let mut app = WgpuApp::with_app_tree(core, WgpuRendererRegistry::with_defaults());
        app.set_surface_size(320, 320, 1.);
        app.update_frame();
        let outer = app.scroll_area_ids()[0];
        let before = rect(&app, id);
        assert!(app
            .core
            .as_ref()
            .unwrap()
            .borrow_mut()
            .tree_mut()
            .set_scale(outer, 0.5));
        app.update_frame();
        // The hit keeps its layout rectangle; the scene paints the trigger elsewhere.
        assert_eq!(rect(&app, id), before);
        let pivot = app
            .layouts
            .iter()
            .find(|l| l.node == outer)
            .unwrap()
            .rect
            .center();
        let at = |p: Point| {
            Point::new(
                pivot.x + (p.x - pivot.x) * 0.5,
                pivot.y + (p.y - pivot.y) * 0.5,
            )
        };
        let painted_center = at(before.center());
        let painted = anchor_in_viewport(
            app.core.as_ref().unwrap().borrow().tree(),
            &app.hit_tests,
            &app.layouts,
            &app.scroll_viewports,
            id,
            app.scene.viewport,
        )
        .expect("the transformed trigger is visible");
        assert!((painted.center().x - painted_center.x).abs() < 0.6);
        assert!((painted.center().y - painted_center.y).abs() < 0.6);
        assert!((painted.size.width - before.size.width * 0.5).abs() < 0.6);
        assert!(
            !rect_contains(painted, before.center()),
            "the layout position is no longer over the trigger"
        );

        // Hovering the old layout position does not open it; hovering where it is painted does.
        over(
            &mut app,
            Rect::new(before.center(), crate::types::Size::new(0., 0.)),
        );
        let now = Instant::now();
        assert!(!app.update_hover_cards(now).0);
        assert!(!hover_card::is_hover_card_open(
            app.core.as_ref().unwrap().borrow().tree(),
            id
        ));
        over(&mut app, painted);
        assert!(app.update_hover_cards(now).0);
        assert!(hover_card::is_hover_card_open(
            app.core.as_ref().unwrap().borrow().tree(),
            id
        ));
        app.rebuild_scene_from_tree();
        let overlay = app
            .hover_cards
            .overlays
            .top_rect()
            .expect("painted preview");
        // Placed against the painted trigger, not the layout rectangle.
        assert!(
            overlay.origin.y >= painted.height_end() - 0.6
                || overlay.bottom() <= painted.origin.y + 0.6
        );
        // The pointer moving onto the painted preview (under the transformed ancestor) keeps the card open.
        over(&mut app, crate::input_router::from_core_rect(overlay));
        app.update_hover_cards(now);
        assert!(hover_card::is_hover_card_open(
            app.core.as_ref().unwrap().borrow().tree(),
            id
        ));
        assert_eq!(app.hover_cards.owner.as_ref().map(|(o, _)| *o), Some(id));
    }
}
