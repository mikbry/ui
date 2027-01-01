//! What the canvas does for a Select's own list, around
//! `mikui_graphics::select_host`.

use super::{now_ms, CanvasApp};
use mikui_core::components::overlay::{self, Input};
use mikui_core::components::select;
use mikui_graphics::select_host::{self, ListFrame, ListHost, ListThumb, Press};
use mikui_graphics::Point;
use mikui_runtime::{NodeId, NodeKind};
use wasm_bindgen::{closure::Closure, JsCast};

#[derive(Default)]
pub(super) struct Lists {
    host: ListHost,
    /// The list's scrollbar thumb, while it is held.
    thumb: Option<ListThumb>,
    /// The pointer whose press the list holds.
    pointer: Option<i32>,
    /// That pointer is a finger inside the list, which must not pan the page.
    pub(super) touching: bool,
    /// An item a key moved to, to be scrolled into view after the next layout.
    reveal: Option<NodeId>,
    /// An arrow step is waiting on the browser.
    scheduled: bool,
}

macro_rules! frame {
    ($app:ident) => {
        ListFrame {
            layouts: &$app.layouts,
            offsets: &mut $app.interaction.scroll_offsets,
            content_lens: &$app.scroll_content_lens,
        }
    };
}

impl CanvasApp {
    /// The open list's trigger and panel.
    pub(super) fn open_list(&self) -> Option<(NodeId, NodeId)> {
        select_host::open_list(self.core.tree(), &self.layouts)
    }

    /// Whether `node` is in an open or closed list, below its trigger.
    pub(super) fn in_list(&self, node: NodeId) -> bool {
        select::list_trigger(self.core.tree(), node).is_some_and(|trigger| trigger != node)
    }

    fn list_hit(&self, point: Point) -> Option<NodeId> {
        mikui_graphics::hit_test(&self.hit_tests, point)
            .filter(|hit| self.overlay_hit_allowed(hit.node, point))
            .map(|hit| hit.node)
    }

    /// A primary press. Returns whether it went no further than the list.
    pub(super) fn list_press(&mut self, point: Point, pointer: i32, touch: bool) -> bool {
        if (self.lists.host.holding() || self.lists.thumb.is_some())
            && self.lists.pointer != Some(pointer)
        {
            return true;
        }
        if self.list_thumb_press(point, pointer, touch) {
            return true;
        }
        let hit = self.list_hit(point);
        let press = self.lists.host.press(
            self.core.tree_mut(),
            hit,
            point,
            &frame!(self),
            now_ms(),
            touch,
        );
        if press == Press::Pass {
            return false;
        }
        self.lists.pointer = Some(pointer);
        let _ = self.canvas.set_pointer_capture(pointer);
        match press {
            Press::Activate(trigger) => {
                self.route_overlay(trigger, Input::Activate);
            }
            _ if touch => {
                self.lists.touching = true;
                let canvas = self.canvas.clone();
                self.begin_overlay_gesture(point, pointer, touch, canvas.as_ref());
            }
            _ => {}
        }
        true
    }

    /// A press on the open list's scrollbar thumb drags it and reaches no
    /// option.
    fn list_thumb_press(&mut self, point: Point, pointer: i32, touch: bool) -> bool {
        let Some((trigger, _)) = self.open_list() else {
            return false;
        };
        let min_len = self.theme.scrollbar().min_thumb_len;
        let thumb = ListThumb::press(
            self.core.tree(),
            trigger,
            &self.scroll_viewports,
            &frame!(self),
            min_len,
            point,
        );
        if thumb.is_none() {
            return false;
        }
        self.lists.host.cancel();
        self.lists.thumb = thumb;
        self.lists.pointer = Some(pointer);
        self.lists.touching = touch;
        let _ = self.canvas.set_pointer_capture(pointer);
        true
    }

    /// Move a held thumb. Returns whether `pointer` holds one.
    pub(super) fn list_drag(&mut self, point: Point, pointer: i32, buttons: u16) -> bool {
        if self.lists.pointer != Some(pointer) {
            return false;
        }
        let min_len = self.theme.scrollbar().min_thumb_len;
        let Some(thumb) = self.lists.thumb.as_mut() else {
            return false;
        };
        let held = buttons & 1 != 0
            && thumb.drag(&self.scroll_viewports, &mut frame!(self), min_len, point);
        if !held {
            self.list_cancel();
        }
        true
    }

    /// Whether `pointer` is the one whose press the list holds.
    pub(super) fn list_holds(&self, pointer: i32) -> bool {
        self.lists.pointer == Some(pointer)
    }

    /// The release of a press the list holds.
    pub(super) fn list_release(&mut self, point: Point, pointer: i32) {
        self.lists.pointer = None;
        self.lists.touching = false;
        let _ = self.canvas.release_pointer_capture(pointer);
        if self.lists.thumb.take().is_some() {
            return;
        }
        // A finger that scrolled the list chooses nothing.
        if self.finish_overlay_gesture(point, pointer) {
            self.lists.host.cancel();
            return;
        }
        let open = self.open_list();
        let hit = self.list_hit(point);
        let Some(action) =
            self.lists
                .host
                .release(self.core.tree_mut(), hit, point, &frame!(self), now_ms())
        else {
            return;
        };
        // A choice or a release outside closed it.
        if let Some((trigger, _)) = open.filter(|_| self.open_list().is_none()) {
            self.focus_overlay_target(trigger);
        }
        if let Some(action) = action {
            self.fire_action_id(action);
        }
    }

    /// The pointer moved.
    pub(super) fn list_moved(&mut self, point: Point) {
        let hit = self.list_hit(point);
        let focus =
            self.lists
                .host
                .moved(self.core.tree_mut(), hit, point, &frame!(self), now_ms());
        if focus.is_some() && self.interaction.focused_node != focus {
            self.set_focused_node(focus);
            self.rebuild_and_render();
        }
        self.schedule_list_step();
    }

    /// Forget a gesture that will not end.
    pub(super) fn list_cancel(&mut self) {
        self.lists.host.cancel();
        self.lists.thumb = None;
        self.lists.pointer = None;
        self.lists.touching = false;
    }

    fn schedule_list_step(&mut self) {
        if self.lists.scheduled {
            return;
        }
        let (Some(at), Some(window)) = (self.lists.host.deadline(), web_sys::window()) else {
            return;
        };
        let owner = self.self_weak.clone();
        let callback = Closure::once_into_js(move || {
            let Some(owner) = owner.upgrade() else { return };
            Self::update(&owner, |app| {
                app.lists.scheduled = false;
                if !app.canvas.is_connected() {
                    return;
                }
                if app
                    .lists
                    .host
                    .tick(app.core.tree_mut(), &mut frame!(app), now_ms())
                {
                    app.rebuild_and_render();
                }
                app.schedule_list_step();
            });
        });
        let delay = (at - now_ms()).ceil().max(1.) as i32;
        self.lists.scheduled = window
            .set_timeout_with_callback_and_timeout_and_arguments_0(callback.unchecked_ref(), delay)
            .is_ok();
    }

    /// The wheel moved what was under the pointer.
    pub(super) fn list_wheeled(&mut self) {
        self.reveal.pointer();
        if let Some(panel) = self.lists.host.wheeled(self.core.tree_mut()) {
            self.set_focused_node(Some(panel));
        }
        self.list_scrolled();
    }

    /// An aligned list grows before its content moves.
    pub(super) fn list_scrolled(&mut self) {
        if let Some((trigger, _)) = self.open_list() {
            select_host::scrolled(self.core.tree_mut(), trigger, &mut frame!(self));
        }
    }

    pub(super) fn reveal_list_item_after_layout(&mut self, node: NodeId) {
        if self.in_list(node) {
            self.lists.reveal = Some(node);
        }
    }

    /// Scroll to the item a key moved to. Returns whether the list moved.
    pub(super) fn reveal_list_item(&mut self) -> bool {
        let Some(node) = self.lists.reveal.take() else {
            return false;
        };
        let before = self.interaction.scroll_offsets.clone();
        // A list can grow to show the item and keep its scroll offset.
        let place = |app: &Self| {
            let tree = app.core.tree();
            let trigger = select::list_trigger(tree, node)?;
            Some(select::list_state(tree, trigger)?.placement.rect)
        };
        let placed = place(self);
        select_host::reveal(self.core.tree_mut(), node, &mut frame!(self));
        before != self.interaction.scroll_offsets || placed != place(self)
    }

    /// The frame with a list a press opened has been drawn.
    pub(super) fn list_drawn(&mut self) {
        self.lists.host.shown(now_ms());
    }

    /// The window changed size.
    pub(super) fn list_resized(&mut self) {
        if let Some(trigger) = select_host::resized(self.core.tree_mut(), &self.layouts) {
            self.focus_overlay_target(trigger);
        }
    }

    /// Escape closes an open list and nothing around it.
    pub(super) fn close_list_on_escape(&mut self) -> bool {
        self.open_list()
            .is_some_and(|(_, panel)| self.route_overlay(panel, Input::Key("Escape")))
    }

    /// A key while the focus is on a Select or in its list. `None` leaves
    /// other elements to the caller.
    pub(super) fn list_key(
        &mut self,
        target: NodeId,
        key: &str,
        repeat: bool,
        shift: bool,
    ) -> Option<bool> {
        let trigger = select::list_trigger(self.core.tree(), target)?;
        let open = self.open_list().is_some_and(|(at, _)| at == trigger);
        if repeat && matches!(key, "Enter" | " " | "Escape") {
            return Some(true);
        }
        // Shift+Tab from an open list stops at the trigger. Tab goes on from it:
        // routing the key would focus the canvas again after the browser has
        // moved on.
        if key == "Tab" && open && shift {
            return Some(self.route_overlay(target, Input::Key("Escape")));
        }
        if key == "Tab" && open {
            overlay::dismiss_on_focus_exit(self.core.tree_mut(), trigger);
            self.set_focused_node(Some(trigger));
            self.rebuild_and_render();
        }
        // Escape is the caller's, which knows what else it may close.
        if matches!(key, "Escape" | "Tab") {
            return Some(false);
        }
        if let Some((action, focus)) =
            select_host::type_character(self.core.tree_mut(), target, key, now_ms())
        {
            self.reveal_list_item_after_layout(focus);
            self.focus_overlay_target(focus);
            if let Some(action) = action {
                self.fire_action_id(action);
            }
            return Some(true);
        }
        if !matches!(
            key,
            "Enter" | " " | "ArrowDown" | "ArrowUp" | "Home" | "End"
        ) || !open && matches!(key, "Home" | "End")
        {
            return Some(false);
        }
        Some(self.route_overlay(target, Input::Key(key)))
    }
}

impl super::CanvasHandle {
    /// Test/debug: each Select list in layout order, with its trigger's box,
    /// what it shows and, while open, its panel, items and focus.
    pub fn debug_select_lists(&self) -> String {
        let app = self.inner.borrow();
        let tree = app.core.tree();
        let rect = |id: NodeId| {
            app.layouts
                .iter()
                .find(|layout| layout.node == id)
                .map(|layout| {
                    let rect = layout.rect;
                    [
                        rect.origin.x,
                        rect.origin.y,
                        rect.size.width,
                        rect.size.height,
                    ]
                })
        };
        let lists = app.layouts.iter().filter_map(|layout| {
            let NodeKind::Custom { props, .. } = &tree.get(layout.node)?.kind else {
                return None;
            };
            if !select::is_list(props) {
                return None;
            }
            let trigger = layout.node;
            let open = app.open_list().is_some_and(|(at, _)| at == trigger);
            let label = |at: &serde_json::Value| {
                at.as_u64()
                    .and_then(|at| props["options"][at as usize].as_str())
            };
            let items: Vec<_> = select::list_items(tree, trigger)
                .iter()
                .enumerate()
                .filter(|_| open)
                .map(|(at, &(control, _))| {
                    serde_json::json!({"label": props["options"][at], "rect": rect(control)})
                })
                .collect();
            let focused = app.interaction.focused_node;
            let focus = if focused == Some(trigger) {
                "trigger".to_owned()
            } else if focused.is_some() && focused == select::list_panel(tree, trigger) {
                "list".to_owned()
            } else {
                select::list_items(tree, trigger)
                    .iter()
                    .position(|&(control, _)| focused == Some(control))
                    .map_or_else(String::new, |at| {
                        format!("option {}", props["options"][at].as_str().unwrap_or(""))
                    })
            };
            // Where the open list was put, for comparing with a page's.
            let kept = open.then(|| select::list_state(tree, trigger)).flatten();
            let side = kept.map(|state| match state.placement.side {
                select::position::ListSide::Bottom => "bottom",
                select::position::ListSide::Top => "top",
                select::position::ListSide::Aligned(_) => "none",
            });
            let text = kept
                .and_then(|_| props["selected"].as_u64())
                .and_then(|at| select::list_items(tree, trigger).get(at as usize))
                .and_then(|&(control, _)| tree.get(control)?.children.first().copied())
                .and_then(rect);
            let scroll = kept
                .and_then(|_| select::list_panel(tree, trigger))
                .and_then(|panel| tree.get(panel)?.children.first().copied())
                .map(|viewport| {
                    app.interaction
                        .scroll_offsets
                        .get(&viewport)
                        .copied()
                        .unwrap_or(0.)
                });
            // Every named box of the open list, in tree order.
            let mut parts = Vec::new();
            // The text of each heading, which `parts` cannot say.
            let mut headings = Vec::new();
            let mut pending: Vec<_> = open
                .then(|| select::list_panel(tree, trigger))
                .flatten()
                .into_iter()
                .collect();
            while let Some(id) = pending.pop() {
                let Some(node) = tree.get(id) else { continue };
                pending.extend(node.children.iter().rev().copied());
                let name = node.class.raw().split_whitespace().last();
                if name == Some("select-label") {
                    let text = node.children.first().and_then(|&id| tree.get(id));
                    if let Some(NodeKind::Text(text)) = text.map(|node| &node.kind) {
                        headings.push(text.content.clone());
                    }
                }
                if let (Some(name), Some(rect)) = (name, rect(id)) {
                    parts.push(serde_json::json!([name, rect]));
                }
            }
            Some(serde_json::json!({
                "parts": parts,
                "headings": headings,
                "placeholder": select::is_placeholder(props),
                "side": side,
                "value_box": kept
                    .and_then(|state| state.input.value)
                    .map(|at| [at.x, at.y, at.width, at.height]),
                "text_box": text,
                "scroll": scroll,
                "trigger": rect(trigger),
                "open": open,
                "shown": select::trigger_label(props),
                "value": select::selected_value(props),
                "selected": label(&props["selected"]),
                "highlighted": open.then(|| label(&props["highlighted"])).flatten(),
                "focus": focus,
                "panel": open
                    .then(|| select::list_panel(tree, trigger).and_then(rect))
                    .flatten(),
                "items": items,
            }))
        });
        serde_json::Value::Array(lists.collect()).to_string()
    }

    /// Test/debug: the shapes painted on and around the open list.
    pub fn debug_select_paint(&self) -> String {
        CanvasApp::update(&self.inner, |app| {
            let Some((scene, _)) = app.rebuild_scene() else {
                return "[]".to_owned();
            };
            let panel = app
                .open_list()
                .and_then(|(_, panel)| app.layouts.iter().find(|layout| layout.node == panel));
            let shapes = panel.map_or_else(Vec::new, |panel| {
                super::painted_shapes(&scene.primitives, panel.rect, false)
            });
            serde_json::Value::Array(shapes).to_string()
        })
    }
}
