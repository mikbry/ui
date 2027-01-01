use super::CanvasApp;
use mikui_core::components::{
    slider,
    view_input::{
        DelayedTick, TabStopOnly, TabindexFocus, VerticalDrag, ViewEvent, ViewInput, ViewResponse,
    },
};
use mikui_graphics::{
    components::ScrollAreaViewport,
    rect_contains, slider_input, tab_place,
    types::{Affine2, CornerRadii},
    view_rounded_clip, HitTestEntry, NodeLayout, Point, Rect, RowArea, WgpuTheme,
};
use mikui_runtime::{
    view_geometry::{is_overlay, ElementAttributes, ViewGeometry},
    AppTree, Direction, NodeId, NodeKind,
};
use std::{cell::RefCell, cmp::Reverse, collections::HashMap, rc::Rc, sync::Arc};
use wasm_bindgen::{closure::Closure, JsCast};

pub(super) fn attribute_ref<'a>(tree: &'a AppTree, id: NodeId, name: &str) -> Option<&'a str> {
    tree.presentation::<ElementAttributes>(id)?
        .0
        .iter()
        .find(|(attribute, _)| *attribute == name)
        .map(|(_, value)| value.as_str())
}

pub(super) fn preserves_focus(tree: &AppTree, id: NodeId) -> bool {
    tree.presentation::<mikui_core::components::view_input::PreservePointerFocus>(id)
        .is_some()
        && attribute_ref(tree, id, "aria-disabled") == Some("true")
}

pub(super) fn is_interactive(tree: &AppTree, id: NodeId) -> bool {
    matches!(tree.get(id).map(|node| &node.kind), Some(NodeKind::View(_)))
        && ViewInput::interactive(tree, id)
        && !attribute_ref(tree, id, "aria-disabled")
            .is_some_and(|value| value.eq_ignore_ascii_case("true"))
}

/// The root of the [`TabindexFocus`] group `id` is a member of.
pub(super) fn group_of(tree: &AppTree, id: NodeId) -> Option<NodeId> {
    ViewInput::owner(tree, id, false).filter(|&root| {
        tree.presentation::<TabindexFocus>(root).is_some()
            && tree
                .binding::<ViewInput>(root)
                .is_some_and(|input| input.interactive.contains(&id))
    })
}

/// What takes the focus, which a disabled member of a group does too.
pub(super) fn may_hold_focus(tree: &AppTree, id: NodeId) -> bool {
    is_interactive(tree, id)
        || group_of(tree, id).is_some()
            && matches!(tree.get(id).map(|node| &node.kind), Some(NodeKind::View(_)))
            && ViewInput::may_focus(tree, id)
}

/// A press on a member of a group, until its release.
#[derive(Clone, Copy)]
pub(super) struct MemberPress {
    pub(super) pointer: i32,
    pub(super) member: NodeId,
    pub(super) touch: bool,
}

pub(super) fn is_tab_stop(tree: &AppTree, id: NodeId) -> bool {
    if tree.presentation::<TabStopOnly>(id).is_some() {
        return true;
    }
    may_hold_focus(tree, id)
        && attribute_ref(tree, id, "tabindex").map_or_else(
            || {
                tree.binding::<mikui_core::headless::link::Link>(id)
                    .is_some()
            },
            |value| value.trim() == "0",
        )
}

/// Capture the callback at dispatch, before layout can retire a windowed row.
/// The canvas update boundary invokes it after releasing the canvas borrow.
fn dispatch(
    tree: &mut AppTree,
    root: NodeId,
    event: ViewEvent<'_>,
    width: f32,
    notifications: &mut Vec<Box<dyn FnOnce()>>,
) -> bool {
    let response = tree.binding::<ViewResponse>(root).cloned();
    let handled = ViewInput::dispatch(tree, root, event, width);
    if let Some(notification) = response.and_then(|response| response.take_notification()) {
        notifications.push(notification);
    }
    handled
}

/// Windowed rows may introduce the first interactive view after startup.
/// Use current layout entries to discover those targets.
pub(super) fn needs_hit_projection(tree: &AppTree, initial: &[NodeId]) -> bool {
    tree.has_windowed_rows()
        || initial.iter().any(|&id| {
            tree.binding::<mikui_core::headless::button::PressAction>(id)
                .is_some()
                || tree
                    .binding::<mikui_core::headless::link::Link>(id)
                    .is_some()
                || tree
                    .binding::<ViewInput>(id)
                    // A disabled Slider's thumbs are still hovered.
                    .is_some_and(|input| {
                        !input.interactive.is_empty() || input.drag_surface.is_some()
                    })
        })
}

/// Views are drawn before their children, while their layout entries are
/// recorded after them. Insert interaction at the start of that subtree's
/// paint order so native controls and nested Views retain precedence.
pub(super) fn project_hits(
    tree: &AppTree,
    layouts: &[NodeLayout],
    hits: &mut Vec<HitTestEntry>,
    rows: &mut [RowArea],
    scroll_viewports: &HashMap<NodeId, ScrollAreaViewport>,
    viewport: Rect,
    theme: &WgpuTheme,
) {
    let interactive: Vec<_> = layouts
        .iter()
        .enumerate()
        .filter(|(_, layout)| {
            (may_hold_focus(tree, layout.node)
                || preserves_focus(tree, layout.node)
                || tab_place::stops_press(tree, layout.node)
                || slider_input::is_thumb(tree, layout.node))
                && !mikui_core::components::overlay::routed(tree, layout.node)
        })
        .collect();
    if interactive.is_empty() {
        return;
    }
    let indices: HashMap<_, _> = layouts
        .iter()
        .enumerate()
        .map(|(i, entry)| (entry.node, i))
        .collect();
    let mut paint_order: Vec<_> = (0..layouts.len()).collect();
    for (index, entry) in layouts.iter().enumerate() {
        if is_overlay(tree, entry.node) {
            continue;
        }
        if let Some(&parent) = tree
            .get(entry.node)
            .and_then(|node| node.parent)
            .and_then(|id| indices.get(&id))
        {
            paint_order[parent] = paint_order[parent].min(paint_order[index]);
        }
    }

    let geometry = HitGeometry {
        tree,
        layouts,
        indices: &indices,
        scroll_viewports,
        viewport,
        theme,
    };
    let mut added: Vec<_> = interactive
        .into_iter()
        .filter_map(|(index, layout)| {
            geometry
                .entry(layout)
                .map(|hit| (paint_order[index], Reverse(index), hit))
        })
        .collect();
    added.sort_unstable_by_key(|&(rank, index, _)| (rank, index));
    let mut added = added.into_iter().peekable();
    let rank_of = |node: NodeId| {
        indices
            .get(&node)
            .map_or((usize::MAX, Reverse(0)), |&index| {
                (paint_order[index], Reverse(index))
            })
    };
    let mut place = |hits: &mut Vec<HitTestEntry>, node: NodeId| {
        let rank = rank_of(node);
        while added.peek().is_some_and(|entry| (entry.0, entry.1) <= rank) {
            hits.push(added.next().unwrap().2);
        }
    };
    // A row counts the hits before it, in the order of the walk.
    let mut rows = rows.iter_mut().peekable();
    for (at, hit) in std::mem::take(hits).into_iter().enumerate() {
        while let Some(row) = rows.next_if(|row| row.after() <= at) {
            place(hits, row.node());
            row.set_after(hits.len());
        }
        place(hits, hit.node);
        hits.push(hit);
    }
    for row in rows {
        place(hits, row.node());
        row.set_after(hits.len());
    }
    hits.extend(added.map(|entry| entry.2));
}

struct HitGeometry<'a> {
    tree: &'a AppTree,
    layouts: &'a [NodeLayout],
    indices: &'a HashMap<NodeId, usize>,
    scroll_viewports: &'a HashMap<NodeId, ScrollAreaViewport>,
    viewport: Rect,
    theme: &'a WgpuTheme,
}

impl HitGeometry<'_> {
    fn entry(&self, layout: &NodeLayout) -> Option<HitTestEntry> {
        let tree = self.tree;
        let node = tree.get(layout.node)?;
        let mut clip = self.viewport;
        let mut rounded = Vec::new();
        let mut transform = Affine2::IDENTITY;
        let mut id = layout.node;
        loop {
            let ancestor = tree.get(id)?;
            let bounds = self.indices.get(&id).map(|&index| self.layouts[index].rect);
            if let Some(bounds) = bounds.filter(|_| !ancestor.transform.is_identity()) {
                let t = ancestor.transform;
                if t.opacity == 0.0 {
                    return None;
                }
                transform =
                    Affine2::around_pivot(bounds.center(), t.rotation, t.scale).compose(&transform);
            }
            if id != layout.node {
                if let Some(scroll) = self.scroll_viewports.get(&id) {
                    clip = clip.intersect(scroll.rect);
                    rounded.push((scroll.rect, CornerRadii::all(scroll.corner_radius)));
                } else if let Some(bounds) = bounds {
                    let clips = tree
                        .presentation::<ViewGeometry>(id)
                        .is_some_and(|style| style.clip);
                    let round = clips
                        .then(|| view_rounded_clip(tree, id, bounds, self.theme))
                        .flatten();
                    if let Some((inner, radii)) = round {
                        clip = clip.intersect(inner);
                        rounded.push((inner, radii));
                    } else if clips || ancestor.class.scrolls_horizontally() {
                        clip = clip.intersect(bounds);
                    }
                }
            }
            if is_overlay(tree, id) {
                if let (Some(bounds), Some(recipe)) = (
                    bounds,
                    tree.presentation::<mikui_style::element::PanelRecipe>(id),
                ) {
                    clip = clip.intersect(bounds);
                    rounded.push((bounds, CornerRadii::all(recipe.radius)));
                }
                break;
            }
            let Some(parent) = ancestor.parent else { break };
            id = parent;
        }
        transform.inverse()?;
        // A thumb is hit beyond its edge, and a disabled one still for its
        // ring.
        let thumb = slider::thumb(tree, layout.node);
        let hit_rect = match thumb {
            Some(_) => slider_input::thumb_hit_rect(layout.rect),
            None => layout.rect,
        };
        let visible = transform.transform_rect_bounds(hit_rect).intersect(clip);
        if visible.size.width <= 0.0 || visible.size.height <= 0.0 {
            return None;
        }
        let radius = tree
            .presentation::<mikui_style::element::Surface>(layout.node)
            .filter(|_| thumb.is_none())
            .map_or_else(
                || {
                    if thumb.is_none()
                        && node.resolved.rounded_lg
                        && node.resolved.background.is_some()
                    {
                        self.theme.card().corner_radius
                    } else {
                        0.0
                    }
                },
                |surface| surface.radius,
            );
        Some(HitTestEntry {
            node: layout.node,
            rect: hit_rect,
            action: mikui_core::headless::button::PressAction::enabled(tree, layout.node),
            // A disabled member only blocks.
            disabled: preserves_focus(tree, layout.node)
                || tab_place::stops_press(tree, layout.node)
                || thumb.is_some_and(|t| t.disabled)
                || group_of(tree, layout.node).is_some() && !is_interactive(tree, layout.node),
            corner_radii: CornerRadii::all(radius),
            clip_rect: Some(clip),
            rounded_clip: (!rounded.is_empty()).then(|| Arc::new(rounded)),
            value_rect: None,
            transform: (transform != Affine2::IDENTITY).then_some(transform),
        })
    }
}

pub(super) struct Interval {
    window: web_sys::Window,
    handle: i32,
    _tick: Closure<dyn FnMut()>,
}

impl Drop for Interval {
    fn drop(&mut self) {
        self.window.clear_interval_with_handle(self.handle);
    }
}

#[derive(Clone, Copy)]
pub(super) struct Drag {
    root: NodeId,
    surface: NodeId,
    /// The press was on a thumb, which shows as held for as long as this.
    on_thumb: bool,
}

impl Drag {
    /// Whether this drags a Slider, which keeps a touch from scrolling.
    pub(super) fn is_slider(&self, tree: &AppTree) -> bool {
        slider::part(tree, self.surface) == Some(slider::SliderPart::Control)
    }
}

impl CanvasApp {
    pub(super) fn begin_view_drag(&mut self, hit: NodeId, point: Point, pointer: i32) -> bool {
        let tree = self.core.tree();
        let Some((root, surface)) = slider_input::drag_of(tree, hit) else {
            return false;
        };
        let drag = Drag {
            root,
            surface,
            on_thumb: slider_input::is_thumb(tree, hit),
        };
        if !self.dispatch_view_drag(drag, point, true) {
            return false;
        }
        self.view_drag = Some(drag);
        self.drag_pointer_id = Some(pointer);
        self.swipe_start = None;
        self.handle_text_field_focus_click(None);
        let _ = self.canvas.set_pointer_capture(pointer);
        self.inputs.focus_canvas = true;
        true
    }

    pub(super) fn move_view_drag(&mut self, point: Point) {
        if let Some(drag) = self.view_drag {
            self.dispatch_view_drag(drag, point, false);
        }
    }

    pub(super) fn finish_view_drag(&mut self, cancelled: bool) -> bool {
        if self.view_drag.take().is_none() {
            return false;
        }
        self.registry.set_held_thumb(None);
        self.pointer.cancel();
        self.pointer_press_active = false;
        if let Some(pointer) = self.drag_pointer_id.take() {
            if cancelled {
                self.cancelled_view_pointer = Some(pointer);
            }
            let _ = self.canvas.release_pointer_capture(pointer);
        }
        true
    }

    fn dispatch_view_drag(&mut self, drag: Drag, point: Point, start: bool) -> bool {
        let tree = self.core.tree();
        if self.confirm_dialog.is_open()
            || !is_interactive(tree, drag.surface)
            || !self.overlay_node_allowed(drag.surface)
            || tree.is_hidden_at_viewport(drag.surface, self.logical_size.0)
            || tree
                .binding::<ViewInput>(drag.root)
                .and_then(|input| input.drag_surface)
                != Some(drag.surface)
        {
            return false;
        }
        // From the layout: a surface as thin as a Slider's can be clipped away
        // while what lies over it is still seen.
        let Some(surface) = self.layouts.iter().find(|l| l.node == drag.surface) else {
            return false;
        };
        let transform = self
            .hit_tests
            .iter()
            .find(|hit| hit.node == drag.surface || hit.node == drag.root)
            .and_then(|hit| hit.transform);
        let Some((fraction, width)) = slider_input::drag_position(
            surface.rect,
            transform,
            point,
            tree.presentation::<VerticalDrag>(drag.surface).is_some(),
            tree.direction(drag.surface) == Direction::Rtl,
        ) else {
            return false;
        };
        let handled = self.dispatch_view_event(
            drag.root,
            ViewEvent::Drag {
                surface: drag.surface,
                width,
                fraction,
                start,
            },
        );
        if handled {
            self.schedule_view_tick(drag.root);
            if let Some(target) = ViewInput::focus_target(self.core.tree(), drag.surface)
                .filter(|&id| self.overlay_node_allowed(id) && is_interactive(self.core.tree(), id))
            {
                self.set_focused_node(Some(target));
                self.registry
                    .set_held_thumb(drag.on_thumb.then_some(target));
            }
        }
        handled
    }

    pub(super) fn schedule_windowed_ticks(&self) {
        // Windowing can lower new views during the walk, after startup.
        // Tickets are consumed once and invalidated when their owner retires.
        if self.core.tree().has_windowed_rows() {
            for layout in &self.layouts {
                self.schedule_view_tick(layout.node);
            }
        }
    }

    fn schedule_view_tick(&self, root: NodeId) {
        let Some(ticket) = DelayedTick::take(self.core.tree(), root) else {
            return;
        };
        let weak = self.self_weak.clone();
        crate::utils::after_delay(ticket.delay, move |elapsed| {
            let Some(owner) = weak.upgrade() else { return };
            CanvasApp::update(&owner, |app| {
                if !ticket.current(app.core.tree(), root) {
                    return;
                }
                ticket.record_elapsed(elapsed);
                if app.dispatch_view_event(root, ViewEvent::Tick) {
                    app.schedule_view_tick(root);
                    app.rebuild_and_render();
                }
            });
        });
    }

    pub(super) fn begin_swipe(&mut self, point: Point, pointer: i32) {
        self.swipe_start = self.layouts.iter().rev().find_map(|layout| {
            if !rect_contains(layout.rect, point) || !self.overlay_hit_allowed(layout.node, point) {
                return None;
            }
            ViewInput::owner(self.core.tree(), layout.node, true).map(|root| (root, point, pointer))
        });
    }

    pub(super) fn end_swipe(&mut self, point: Point, pointer: i32) -> bool {
        let Some((id, start, owner)) = self.swipe_start else {
            return false;
        };
        if pointer != owner {
            return false;
        }
        self.swipe_start = None;
        self.dispatch_view_event(
            id,
            ViewEvent::Swipe {
                dx: point.x - start.x,
                dy: point.y - start.y,
            },
        )
    }

    pub(super) fn dispatch_view_control(&mut self, control: NodeId, key: Option<&str>) -> bool {
        if !self.overlay_node_allowed(control)
            || self
                .core
                .tree()
                .is_hidden_at_viewport(control, self.logical_size.0)
            || (ViewInput::interactive(self.core.tree(), control)
                && !is_interactive(self.core.tree(), control)
                // A key, never an activation, reaches a disabled member.
                && !(key.is_some() && may_hold_focus(self.core.tree(), control)))
        {
            return false;
        }
        let Some(root) = ViewInput::owner(self.core.tree(), control, false) else {
            return false;
        };
        let handled = self.dispatch_view_event(
            root,
            key.map_or(ViewEvent::Activate(control), |key| {
                ViewEvent::Key(control, key)
            }),
        );
        if handled {
            self.schedule_view_tick(root);
        }
        if handled {
            let response = self.core.tree().binding::<ViewResponse>(root).cloned();
            let requested = response.as_ref().and_then(ViewResponse::take_focus);
            if response
                .as_ref()
                .is_some_and(ViewResponse::take_overlay_change)
            {
                self.rebuild_and_render();
            }
            let target = requested.or_else(|| {
                may_hold_focus(self.core.tree(), control)
                    .then(|| ViewInput::focus_target(self.core.tree(), control))
                    .flatten()
            });
            if let Some(target) = target.filter(|&id| {
                self.overlay_node_allowed(id)
                    && !self
                        .core
                        .tree()
                        .is_hidden_at_viewport(id, self.logical_size.0)
            }) {
                // A view can reveal a new subtree and focus it in one
                // event. The previous layout cannot scroll to that target.
                if requested.is_some() && self.layouts.iter().all(|layout| layout.node != target) {
                    self.rebuild_and_render();
                }
                // An activation in a group keeps what moved the focus last.
                if key.is_none() && group_of(self.core.tree(), control).is_some() {
                    self.move_focus(target);
                } else {
                    self.apply_tab_press(target);
                }
            }
        }
        handled
    }

    /// The user moved the focus to `member`. Its view hears it, if it is one
    /// of a group.
    pub(super) fn focus_view_member(&mut self, member: NodeId) {
        let Some(root) = group_of(self.core.tree(), member) else {
            return;
        };
        if self.dispatch_view_event(root, ViewEvent::Focus(member)) {
            self.schedule_view_tick(root);
        }
    }

    /// A press that nothing takes. See [`mikui_graphics::tab_place`].
    pub(super) fn press_blank(&mut self, cursor: Point, touch: bool) {
        if !tab_place::blank(self.core.tree(), &self.hit_tests, cursor)
            || self.overlay_modal_open()
            || self.inside_focused_anchor(cursor)
            || self.popovers.top().is_some()
        {
            return;
        }
        let tree = self.core.tree();
        self.tab_place = tab_place::under(tree, &self.layouts, cursor);
        // A finger that goes down may only be scrolling.
        let focused = self.interaction.focused_node.filter(|_| !touch);
        if focused.is_some_and(|id| tab_place::drops(tree, id)) {
            self.set_focused_node(None);
        }
    }

    /// A mouse goes down on a member: it takes the focus, or drops it when it
    /// is disabled.
    pub(super) fn press_view_member(&mut self, member: NodeId) {
        let target = Some(member).filter(|&id| is_interactive(self.core.tree(), id));
        self.handle_text_field_focus_click(target);
        self.set_focused_node(target);
        if let Some(target) = target {
            self.inputs.focus_canvas = true;
            self.focus_view_member(target);
        } else {
            self.tab_place = tab_place::group(self.core.tree(), member);
        }
    }

    /// The browser would still focus the canvas, which reads as a Tab into it.
    pub(super) fn pressed_disabled_member(&self, member: NodeId) -> bool {
        group_of(self.core.tree(), member).is_some() && !is_interactive(self.core.tree(), member)
    }

    /// The member of a group under `cursor`, a disabled one too.
    pub(super) fn member_at(&self, cursor: Point) -> Option<NodeId> {
        mikui_graphics::pointer::hit_entry(&self.hit_tests, cursor)
            .map(|hit| hit.node)
            .filter(|&id| {
                group_of(self.core.tree(), id).is_some() && self.overlay_hit_allowed(id, cursor)
            })
    }

    /// The right button moves the focus as the left one does.
    /// Whether it was on a disabled one.
    pub(super) fn right_press_member(&mut self, cursor: Point) -> bool {
        if self.confirm_dialog.is_open()
            || self.pointer_press_active
            || !self.overlay.permits_position(cursor)
            || !self.mouse_input_allowed_given_open_alert_dialog(cursor)
        {
            return false;
        }
        let Some(member) = self.member_at(cursor) else {
            return false;
        };
        self.interaction.pointer_input(Some(member));
        if let Some(root) = group_of(self.core.tree(), member) {
            if is_interactive(self.core.tree(), member) {
                self.dispatch_view_event(root, ViewEvent::SecondaryPress(member));
            }
        }
        self.press_view_member(member);
        self.rebuild_and_render();
        self.pressed_disabled_member(member)
    }

    /// Assistive technology set a thumb's value. Focus stays where it is.
    pub(super) fn set_slider_value(&mut self, thumb: NodeId, value: f32) {
        if !self.overlay_node_allowed(thumb) || !is_interactive(self.core.tree(), thumb) {
            return;
        }
        let Some(root) = ViewInput::owner(self.core.tree(), thumb, false) else {
            return;
        };
        self.dispatch_view_event(root, ViewEvent::Value(thumb, value));
        self.rebuild_and_render();
    }

    pub(super) fn resize_input_views(&mut self) {
        ViewInput::resize_all(self.core.tree_mut(), self.logical_size.0);
    }

    fn dispatch_view_event(&mut self, root: NodeId, event: ViewEvent<'_>) -> bool {
        dispatch(
            self.core.tree_mut(),
            root,
            event,
            self.logical_size.0,
            &mut self.view_notifications,
        )
    }
}

pub(super) fn start(app: &Rc<RefCell<CanvasApp>>) {
    let Some(window) = web_sys::window() else {
        return;
    };
    let inputs = {
        let host = app.borrow();
        let tree = host.core.tree();
        tree.nodes()
            .filter_map(|node| {
                let input = tree.binding::<ViewInput>(node.id);
                if input.is_none()
                    && tree
                        .binding::<mikui_core::headless::button::PressAction>(node.id)
                        .is_none()
                    && tree
                        .binding::<mikui_core::headless::link::Link>(node.id)
                        .is_none()
                {
                    return None;
                }
                Some((node.id, input.and_then(|input| input.interval)))
            })
            .collect::<Vec<_>>()
    };
    for (id, interval) in inputs {
        app.borrow_mut().input_views.push(id);
        app.borrow().schedule_view_tick(id);
        let Some(delay) = interval else { continue };
        let weak = Rc::downgrade(app);
        let tick = Closure::<dyn FnMut()>::new(move || {
            let Some(owner) = weak.upgrade() else { return };
            CanvasApp::update(&owner, |app| {
                if !app.canvas.is_connected() || app.confirm_dialog.is_open() {
                    return;
                }
                let hovered = app
                    .pointer
                    .cursor_logical(app.device_pixel_ratio)
                    .is_some_and(|p| {
                        app.layouts
                            .iter()
                            .any(|l| l.node == id && rect_contains(l.rect, p))
                    });
                let focused = std::iter::successors(app.interaction.focused_node, |&node| {
                    app.core.tree().get(node)?.parent
                })
                .any(|node| node == id);
                if !hovered && !focused && app.dispatch_view_event(id, ViewEvent::Tick) {
                    app.rebuild_and_render();
                }
            });
        });
        if let Ok(handle) = window.set_interval_with_callback_and_timeout_and_arguments_0(
            tick.as_ref().unchecked_ref(),
            delay.as_millis() as i32,
        ) {
            app.borrow_mut().input_intervals.push(Interval {
                window: window.clone(),
                handle,
                _tick: tick,
            });
        }
    }
    let mut host = app.borrow_mut();
    if !host.input_views.is_empty() {
        host.resize_input_views();
        host.rebuild_and_render();
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use mikui_core::components::{Mikui, RadioCards, View};
    use mikui_graphics::{hit_test, Size};
    use wasm_bindgen_test::wasm_bindgen_test;

    fn rect(x: f32, y: f32, width: f32, height: f32) -> Rect {
        Rect::new(Point::new(x, y), Size::new(width, height))
    }

    #[wasm_bindgen_test]
    fn a_standalone_press_target_cancels_when_its_scope_is_disabled() {
        use mikui_core::{components::Marker, headless::button::PressAction};
        use mikui_graphics::pointer::KeyboardActivation;
        use mikui_runtime::view_geometry::DisabledScope;
        let mut app = Mikui::new().child(View::new().child(Marker::new("Revert").on_press(|| {})));
        let tree = app.tree_mut();
        let scope = tree.get(tree.root()).unwrap().children[0];
        let id = tree.get(scope).unwrap().children[0];
        assert!(is_tab_stop(tree, id));
        assert!(needs_hit_projection(tree, &[id]));
        let area = rect(0., 0., 160., 28.);
        let mut hits = vec![];
        project_hits(
            tree,
            &[NodeLayout {
                node: id,
                rect: area,
            }],
            &mut hits,
            &mut [],
            &HashMap::new(),
            area,
            &WgpuTheme::default(),
        );
        let target = hit_test(&hits, Point::new(50., 20.)).unwrap();
        assert_eq!(target.action, PressAction::enabled(tree, id));
        assert!(target.action.is_some());
        let press = KeyboardActivation::new(tree, id, 160., " ").unwrap();
        tree.set_presentation(scope, DisabledScope);
        assert!(!is_tab_stop(tree, id));
        assert!(press.release(tree, id, Some(id), 160., " ").is_none());
        assert_eq!(PressAction::enabled(tree, id), None);
    }

    #[wasm_bindgen_test]
    fn the_list_of_a_disabled_tabs_keeps_a_press_from_what_it_lies_over() {
        use mikui_core::components::{tabs, Tabs};
        for disabled in [true, false] {
            let app = Mikui::new()
                .child(View::new())
                .child(Tabs::new().tab("A", View::new()).disabled(disabled));
            let tree = app.tree();
            let top = &tree.get(tree.root()).unwrap().children;
            let read = tabs::read(tree, top[1]).unwrap();
            let area = rect(0., 0., 160., 32.);
            let layouts = [
                (top[0], area),
                (read.triggers[0], rect(3., 3., 60., 26.)),
                (read.list, area),
            ]
            .map(|(node, rect)| NodeLayout { node, rect });
            let below = HitTestEntry {
                node: top[0],
                rect: area,
                action: None,
                disabled: false,
                corner_radii: CornerRadii::all(0.),
                clip_rect: None,
                rounded_clip: None,
                value_rect: None,
                transform: None,
            };
            let mut hits = vec![below];
            project_hits(
                tree,
                &layouts,
                &mut hits,
                &mut [],
                &HashMap::new(),
                area,
                &WgpuTheme::default(),
            );
            let at = Point::new(20., 16.);
            let hit = hit_test(&hits, at).map(|hit| hit.node);
            assert_eq!(hit, (!disabled).then_some(read.triggers[0]));
            assert_eq!(tab_place::blank(tree, &hits, at), disabled);
        }
    }

    #[wasm_bindgen_test]
    fn newly_mounted_container_links_receive_hits_without_initial_inputs() {
        use mikui_core::components::{Item, ScrollArea};
        use mikui_core::headless::link::Link;
        let mut app = Mikui::new().child(ScrollArea::windowed(
            80,
            std::num::NonZeroU32::new(72).unwrap(),
            |row| {
                let item = Item::new(format!("Row {row}"));
                if row == 50 {
                    item.link("#details")
                } else {
                    item
                }
            },
        ));
        let tree = app.tree_mut();
        let area = tree.get(tree.root()).unwrap().children[0];
        tree.sync_windowed_rows(area, 0..2).unwrap();
        assert!(tree
            .nodes()
            .all(|node| tree.binding::<Link>(node.id).is_none()));
        tree.sync_windowed_rows(area, 50..52).unwrap();
        let link = tree
            .nodes()
            .find(|node| tree.binding::<Link>(node.id).is_some())
            .unwrap()
            .id;
        assert!(needs_hit_projection(tree, &[]));
        let viewport = rect(0., 0., 200., 144.);
        let layouts = [
            NodeLayout {
                node: link,
                rect: rect(0., 0., 200., 72.),
            },
            NodeLayout {
                node: area,
                rect: viewport,
            },
        ];
        let mut hits = vec![];
        project_hits(
            tree,
            &layouts,
            &mut hits,
            &mut [],
            &HashMap::from([(area, ScrollAreaViewport::new(viewport, 0., 0.))]),
            viewport,
            &WgpuTheme::default(),
        );
        assert_eq!(hit_test(&hits, Point::new(50., 20.)).unwrap().node, link);
        assert!(is_tab_stop(tree, link));
        tree.sync_windowed_rows(area, 60..62).unwrap();
        assert!(!is_tab_stop(tree, link));
    }

    #[wasm_bindgen_test]
    fn a_lazy_view_notification_survives_retiring_its_row() {
        use mikui_core::{
            components::{Questionnaire, ScrollArea},
            headless::questionnaire::{Choice, Item},
        };
        use std::{cell::Cell, num::NonZeroU32};

        let submissions = Rc::new(Cell::new(0));
        let mut app =
            Mikui::new().child(ScrollArea::windowed(80, NonZeroU32::new(180).unwrap(), {
                let submissions = submissions.clone();
                move |row| {
                    let submissions = submissions.clone();
                    Questionnaire::new(vec![Item::new("answer")
                        .required(true)
                        .choice(Choice::new(row.to_string()).default_checked(true))])
                    .on_submit(move |submission, _| {
                        assert_eq!(submission.get("answer").unwrap().values, [row.to_string()]);
                        submissions.set(submissions.get() + 1);
                    })
                }
            }));
        let tree = app.tree_mut();
        let area = tree.get(tree.root()).unwrap().children[0];
        assert!(tree
            .nodes()
            .all(|node| tree.binding::<ViewResponse>(node.id).is_none()));
        tree.sync_windowed_rows(area, 50..51).unwrap();
        let submit = tree
            .nodes()
            .find(|node| attribute_ref(tree, node.id, "data-slot") == Some("questionnaire-submit"))
            .unwrap()
            .id;
        let form = ViewInput::owner(tree, submit, false).unwrap();
        let mut notifications = Vec::new();
        assert!(dispatch(
            tree,
            form,
            ViewEvent::Activate(submit),
            640.,
            &mut notifications,
        ));
        assert_eq!(submissions.get(), 0);
        assert_eq!(notifications.len(), 1);
        tree.sync_windowed_rows(area, 60..61).unwrap();
        assert!(tree.get(form).is_none());
        for notify in notifications {
            notify();
        }
        assert_eq!(submissions.get(), 1);
    }

    #[wasm_bindgen_test]
    fn interactive_views_respect_clips_child_hits_and_roving_tab_order() {
        let mut app = Mikui::new().child(
            View::new().child(
                RadioCards::new("Delivery")
                    .option("Standard", "Two days")
                    .option("Express", "Tomorrow"),
            ),
        );
        let tree = app.tree_mut();
        let container = tree.get(tree.root()).unwrap().children[0];
        let group = tree.get(container).unwrap().children[0];
        let first = tree.get(group).unwrap().children[0];
        let second = tree.get(group).unwrap().children[1];
        let child = tree.push_view(first, "").unwrap();
        tree.set_presentation(
            container,
            ViewGeometry {
                clip: true,
                ..ViewGeometry::default()
            },
        );
        let layouts = [
            NodeLayout {
                node: child,
                rect: rect(0.0, 0.0, 20.0, 24.0),
            },
            NodeLayout {
                node: first,
                rect: rect(0.0, 0.0, 100.0, 24.0),
            },
            NodeLayout {
                node: second,
                rect: rect(0.0, 24.0, 100.0, 24.0),
            },
            NodeLayout {
                node: group,
                rect: rect(0.0, 0.0, 100.0, 48.0),
            },
            NodeLayout {
                node: container,
                rect: rect(0.0, 0.0, 80.0, 36.0),
            },
        ];
        let child_hit = HitTestEntry {
            node: child,
            rect: layouts[0].rect,
            action: None,
            disabled: false,
            corner_radii: CornerRadii::all(0.0),
            clip_rect: None,
            rounded_clip: None,
            value_rect: None,
            transform: None,
        };
        let mut hits = vec![child_hit];
        project_hits(
            tree,
            &layouts,
            &mut hits,
            &mut [],
            &HashMap::new(),
            rect(0.0, 0.0, 200.0, 100.0),
            &WgpuTheme::default(),
        );
        assert_eq!(hit_test(&hits, Point::new(10.0, 12.0)).unwrap().node, child);
        assert_eq!(hit_test(&hits, Point::new(40.0, 12.0)).unwrap().node, first);
        assert_eq!(
            hit_test(&hits, Point::new(40.0, 30.0)).unwrap().node,
            second
        );
        assert!(hit_test(&hits, Point::new(90.0, 12.0)).is_none());
        assert!(hit_test(&hits, Point::new(40.0, 40.0)).is_none());
        assert_eq!(super::super::focus_order(tree, &layouts), vec![first]);

        // With a radius, hits are cut to the round inside of the border.
        tree.set_presentation(
            container,
            mikui_style::element::Surface {
                fill: mikui_style::element::Paint::Background,
                radius: 12.0,
                stroke: Some((mikui_style::element::Paint::Border, 2.0)),
            },
        );
        let mut round = Vec::new();
        project_hits(
            tree,
            &layouts,
            &mut round,
            &mut [],
            &HashMap::new(),
            rect(0.0, 0.0, 200.0, 100.0),
            &WgpuTheme::default(),
        );
        assert_eq!(
            hit_test(&round, Point::new(10.0, 12.0)).unwrap().node,
            first
        );
        // In the corner of the box, and on the border.
        assert!(hit_test(&round, Point::new(3.0, 3.0)).is_none());
        assert!(hit_test(&round, Point::new(1.0, 12.0)).is_none());

        assert!(ViewInput::dispatch(
            tree,
            group,
            ViewEvent::Key(first, "ArrowRight"),
            200.0
        ));
        assert_eq!(ViewInput::focus_target(tree, first), Some(second));
        assert_eq!(super::super::focus_order(tree, &layouts), vec![second]);
        assert!(ViewInput::dispatch(
            tree,
            group,
            ViewEvent::Activate(first),
            200.0
        ));
        assert_eq!(ViewInput::focus_target(tree, second), Some(first));
    }

    #[wasm_bindgen_test]
    fn a_disabled_member_of_a_group_keeps_a_press_from_what_is_behind_it() {
        use mikui_core::components::view_input::TabindexFocus;
        fn nothing(_: &mut AppTree, _: NodeId, _: ViewEvent<'_>, _: f32) -> bool {
            false
        }
        let mut tree = AppTree::new();
        let behind = tree.push_view(tree.root(), "").unwrap();
        let root = tree.push_view(tree.root(), "").unwrap();
        let member = tree.push_view(root, "").unwrap();
        tree.set_presentation(
            member,
            ElementAttributes(vec![("aria-disabled", "true".into())]),
        );
        tree.set_binding(root, ViewInput::group(root, vec![member], nothing));
        tree.set_presentation(root, TabindexFocus);
        let area = rect(0., 0., 100., 20.);
        let mut hits = vec![HitTestEntry {
            node: behind,
            rect: area,
            action: None,
            disabled: false,
            corner_radii: CornerRadii::all(0.),
            clip_rect: None,
            rounded_clip: None,
            value_rect: None,
            transform: None,
        }];
        let layouts = [behind, member].map(|node| NodeLayout { node, rect: area });
        project_hits(
            &tree,
            &layouts,
            &mut hits,
            &mut [],
            &HashMap::new(),
            area,
            &WgpuTheme::default(),
        );
        assert!(hit_test(&hits, Point::new(50., 10.)).is_none());
    }
}
