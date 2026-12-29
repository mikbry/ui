//! Wheel and bars of the `ScrollArea`s. Who takes what is asked from
//! [`mikui_graphics::scroll_input`], as native windows do.

use mikui_graphics::scroll_input::{BarAxis, BarDrag, BarHit, ScrollAreas, WheelY};

use super::*;

/// The bar a pointer holds. `drag` is `None` once the bar is gone: the rest
/// of that gesture then does nothing.
pub(super) struct HeldBar {
    pub(super) pointer: i32,
    drag: Option<BarDrag>,
}

impl CanvasApp {
    pub(super) fn scroll_model(&self) -> ScrollAreas<'_> {
        ScrollAreas {
            tree: self.core.tree(),
            areas: &self.scroll_areas,
            viewports: &self.scroll_viewports,
            heights: &self.scroll_content_lens,
            widths: &self.scroll_content_widths,
            offsets_y: &self.interaction.scroll_offsets,
            offsets_x: &self.interaction.scroll_offsets_x,
        }
    }

    /// Left and Right, for the area that takes Up and Down. A text field
    /// keeps them.
    pub(super) fn apply_arrow_x(&mut self, area: NodeId, right: bool) -> bool {
        if self.core.tree().focused_text_field().is_some() {
            return false;
        }
        let offset = self
            .scroll_model()
            .arrow_x(area, right, Self::WHEEL_LINE_HEIGHT_PX);
        let Some(offset) = offset else {
            return false;
        };
        self.interaction.scroll_offsets_x.insert(area, offset);
        true
    }

    /// Focus into view sideways: `rect` is what `target` shows.
    pub(super) fn reveal_x(&mut self, target: NodeId, rect: Rect) -> bool {
        let moved = self
            .scroll_model()
            .reveal_x(target, rect, |id| self.overlay_scroll_parent(target, id));
        let changed = !moved.is_empty();
        self.interaction.scroll_offsets_x.extend(moved);
        changed
    }

    /// Whether the overlays and an open dialog let `id` scroll at `point`.
    fn scroll_allowed(&self, id: NodeId, point: Point, dialog: Option<NodeId>) -> bool {
        self.overlay_hit_allowed(id, point)
            && dialog.is_none_or(|trigger| {
                mikui_core::components::alert_dialog::trigger_for(self.core.tree(), id)
                    == Some(trigger)
            })
    }

    fn bar_allowed(&self, id: NodeId, point: Point, dialog: Option<NodeId>) -> bool {
        use mikui_core::components::alert_dialog;
        // A bar has no hit entry for an alert dialog's gate to find.
        let open = alert_dialog::open_trigger_ids(self.core.tree());
        self.scroll_allowed(id, point, dialog)
            && (open.is_empty()
                || alert_dialog::trigger_for(self.core.tree(), id)
                    .is_some_and(|trigger| open.contains(&trigger)))
            && self
                .popovers
                .top()
                .is_none_or(|panel| panel.contains(self.core.tree(), id))
    }

    /// Whether something painted over the areas has the pointer.
    fn under_popup(&self, point: Point) -> bool {
        self.confirm_dialog.is_open()
            || !self.overlay.permits_position(point)
            || self.dropdowns.contains(point)
            || self.comboboxes.covers(point)
            || mikui_graphics::select_host::over_list(self.core.tree(), &self.layouts, point)
    }

    /// The drawn bar that a pointer at `point` is on.
    pub(super) fn bar_under(&self, point: Point) -> Option<BarHit> {
        if self.under_popup(point) {
            return None;
        }
        let dialog = self.generic_dialog_bounds().map(|(trigger, _)| trigger);
        self.scroll_model()
            .bar_at(point, |id| self.bar_allowed(id, point, dialog))
    }

    /// Whether the pointer holds a bar or is on one: nothing under it is
    /// hovered then.
    pub(super) fn over_bar(&self) -> bool {
        self.held_bar.is_some()
            || self
                .pointer
                .cursor_logical(self.device_pixel_ratio)
                .is_some_and(|point| self.bar_under(point).is_some())
    }

    pub(super) fn press_bar(&mut self, hit: BarHit, point: Point, pointer: i32) {
        let Some((drag, offset)) = self.scroll_model().press(hit, point) else {
            return;
        };
        self.set_bar_offset(drag, offset);
        self.held_bar = Some(HeldBar {
            pointer,
            drag: Some(drag),
        });
        // Without the capture the drag still follows the pointer on the canvas.
        let _ = self.canvas.set_pointer_capture(pointer);
    }

    pub(super) fn move_held_bar(&mut self, point: Point) {
        let Some(drag) = self.held_bar.as_ref().and_then(|held| held.drag) else {
            return;
        };
        match self.scroll_model().drag(drag, point) {
            Some(offset) => self.set_bar_offset(drag, offset),
            None => self.drop_removed_bar(),
        }
    }

    /// After a walk: a bar goes with its area or its overflow.
    pub(super) fn drop_removed_bar(&mut self) {
        let Some(drag) = self.held_bar.as_ref().and_then(|held| held.drag) else {
            return;
        };
        if !self.scroll_model().has_bar(drag.area, drag.axis) {
            if let Some(held) = &mut self.held_bar {
                held.drag = None;
            }
        }
    }

    /// Returns whether a bar was held.
    pub(super) fn let_go_of_bar(&mut self) -> bool {
        let Some(held) = self.held_bar.take() else {
            return false;
        };
        let _ = self.canvas.release_pointer_capture(held.pointer);
        true
    }

    fn set_bar_offset(&mut self, drag: BarDrag, offset: f32) {
        let offsets = match drag.axis {
            BarAxis::Vertical => &mut self.interaction.scroll_offsets,
            BarAxis::Horizontal => &mut self.interaction.scroll_offsets_x,
        };
        offsets.insert(drag.area, offset);
    }

    /// Whether a wheel at `point` is for an area with a drawn bar, or for one
    /// of those bars.
    pub(super) fn wheel_over_drawn_area(&self, point: Point) -> bool {
        let dialog = self.generic_dialog_bounds().map(|(trigger, _)| trigger);
        self.bar_under(point).is_some()
            || self
                .scroll_model()
                .over_drawn_area(point, |id| self.scroll_allowed(id, point, dialog))
    }

    /// The height of a page of a built-in panel's area.
    fn frameless_height(&self, id: NodeId) -> f32 {
        let area = self.scroll_viewports.get(&id).copied().or_else(|| {
            let (_, rect) = self.scroll_areas.iter().find(|&&(area, _)| area == id)?;
            Some(ScrollAreaViewport::new(
                *rect,
                self.theme.scroll_area_container().corner_radius,
                self.theme.tokens.spacing.stroke_width_hairline,
            ))
        });
        area.map_or(0.0, |area| area.rect.size.height)
    }

    /// Scrolls the areas a wheel at `point` reaches, and returns whether an
    /// offset changed. The deltas are those of the DOM event.
    pub(super) fn wheel_areas(
        &mut self,
        point: Point,
        (delta_x, delta_y): (f64, f64),
        delta_mode: u32,
        shift: bool,
    ) -> bool {
        const DOM_DELTA_PAGE: u32 = 2;
        let dialog = self.generic_dialog_bounds().map(|(trigger, _)| trigger);
        let under_popup = self.under_popup(point);
        let pages = delta_mode == DOM_DELTA_PAGE;
        let unit = if delta_mode == 1 {
            Self::WHEEL_LINE_HEIGHT_PX
        } else {
            1.0
        };
        let delta = (delta_x as f32 * unit, delta_y as f32 * unit);
        let allowed = |id| self.scroll_allowed(id, point, dialog);
        let bars = |id| !under_popup && self.bar_allowed(id, point, dialog);
        let model = self.scroll_model();
        let wheel = if pages {
            model.wheel_pages(point, delta, shift, allowed, bars)
        } else {
            model.wheel(point, delta, shift, allowed, bars)
        };
        let offset = |offsets: &HashMap<NodeId, f32>, id| offsets.get(&id).copied().unwrap_or(0.0);
        let mut across = None;
        if let Some((id, to)) = wheel.x {
            across = Some((id, offset(&self.interaction.scroll_offsets_x, id)));
            self.interaction.scroll_offsets_x.insert(id, to);
        }
        let down = match wheel.y {
            WheelY::Nobody => None,
            WheelY::Area(id, to) => {
                let before = offset(&self.interaction.scroll_offsets, id);
                self.interaction.scroll_offsets.insert(id, to);
                Some((id, before))
            }
            WheelY::Frameless(id) => {
                let before = offset(&self.interaction.scroll_offsets, id);
                let height = self.frameless_height(id);
                // Unbounded: the walk clamps.
                let mut state = ScrollState::new(f32::MAX / 4.0, 0.0);
                state.scroll_to(before);
                state.apply_wheel(
                    Self::wheel_delta(delta_y, delta_mode, height),
                    Self::WHEEL_LINE_HEIGHT_PX,
                );
                self.interaction.scroll_offsets.insert(id, state.offset());
                Some((id, before))
            }
        };
        if down.is_some() {
            self.list_wheeled();
        }
        if across.is_none() && down.is_none() {
            return false;
        }
        self.rebuild_and_render();
        across.is_some_and(|(id, before)| offset(&self.interaction.scroll_offsets_x, id) != before)
            || down
                .is_some_and(|(id, before)| offset(&self.interaction.scroll_offsets, id) != before)
    }
}
