use super::{canvas_origin, CanvasApp, CanvasError, CanvasHandle};
use crate::{date_picker::WebDatePicker, dialog::WebDialog};
use mikui_graphics::{rect_contains, Point, Rect};
use mikui_runtime::rich_text::RichText;
use mikui_runtime::{NodeId, NodeKind, StyleClass};
use std::cell::RefCell;
use std::rc::Rc;
use wasm_bindgen::JsCast;
use web_sys::{HtmlElement, WheelEvent};

pub(super) fn is_group(class: &StyleClass) -> bool {
    use mikui_runtime::conversation::ConversationSlot;
    class.conversation() == Some(ConversationSlot::AttachmentGroup) || class.scrolls_horizontally()
}

pub(super) struct BrowserDatePicker {
    picker: Rc<WebDatePicker>,
    input: Option<NodeId>,
    before_open: Rc<dyn Fn(Option<String>)>,
}

/// Put a picker's own, unseen trigger over the painted one.
fn stand_anchor(anchor: &HtmlElement, canvas: &web_sys::DomRect, rect: Rect) {
    let style = anchor.style();
    let _ = style.set_property("position", "fixed");
    for (name, value) in [
        ("left", canvas.left() + f64::from(rect.origin.x)),
        ("top", canvas.top() + f64::from(rect.origin.y)),
        ("width", f64::from(rect.size.width)),
        ("height", f64::from(rect.size.height)),
    ] {
        let _ = style.set_property(name, &format!("{value}px"));
    }
}

impl CanvasHandle {
    /// Anchor a native date picker to a painted Button. The browser owns
    /// the Calendar popup and the canvas owns the visible trigger.
    pub fn attach_browser_date_picker(
        &self,
        trigger: NodeId,
        input: Option<NodeId>,
        picker: Rc<WebDatePicker>,
        before_open: impl Fn(Option<String>) + 'static,
    ) -> Result<(), CanvasError> {
        let owner = Rc::downgrade(&self.inner);
        CanvasApp::update(&self.inner, |app| {
            if !matches!(
                app.core.tree().get(trigger).map(|node| &node.kind),
                Some(NodeKind::Button(props)) if !props.disabled && props.on_press.is_some()
            ) {
                return Err(CanvasError(
                    "a browser date picker needs an actionable canvas Button".into(),
                ));
            }
            picker.set_return_focus(move || {
                if let Some(app) = owner.upgrade() {
                    CanvasApp::tab_to(&app, trigger);
                }
            });
            app.browser_date_pickers.insert(
                trigger,
                BrowserDatePicker {
                    picker,
                    input,
                    before_open: Rc::new(before_open),
                },
            );
            Ok(())
        })
    }

    /// Reflect a browser picker selection in the painted controls. A
    /// description made from markup reads the new message as markup too.
    pub fn date_picker_binding(
        &self,
        trigger: NodeId,
        input: Option<NodeId>,
        description: Option<NodeId>,
    ) -> impl Fn(Option<&str>, Option<&str>) + 'static {
        let owner = Rc::downgrade(&self.inner);
        // A muted trigger shows a placeholder.
        let placeholder = {
            use mikui_style::element::{Foreground, Paint};
            let app = self.inner.borrow();
            let tree = app.core.tree();
            match tree.get(trigger).map(|node| &node.kind) {
                Some(NodeKind::Button(props))
                    if tree
                        .presentation::<Foreground>(trigger)
                        .is_some_and(|tone| tone.0 == Paint::MutedForeground) =>
                {
                    Some(props.label.clone())
                }
                _ => None,
            }
        };
        move |value, note| {
            let Some(owner) = owner.upgrade() else { return };
            CanvasApp::update(&owner, |app| {
                let tree = app.core.tree_mut();
                if let Some(value) = value {
                    if let Some(input) = input {
                        tree.set_text_field_value(input, value, value.len(), None);
                    } else {
                        tree.set_button_label(trigger, value);
                        // A chosen value takes the colours of the Button's
                        // variant, and the placeholder the muted one again
                        // when it comes back.
                        use mikui_style::element::{Foreground, HoverForeground, Paint};
                        if let Some(placeholder) = &placeholder {
                            if placeholder == value {
                                let muted = Paint::MutedForeground;
                                tree.set_presentation(trigger, Foreground(muted));
                                tree.set_presentation(trigger, HoverForeground(muted));
                            } else {
                                tree.clear_presentation::<Foreground>(trigger);
                                tree.clear_presentation::<HoverForeground>(trigger);
                            }
                        }
                    }
                }
                if let Some((id, message)) = description.zip(note) {
                    if tree.rich_text(id).is_some() {
                        tree.set_rich_text(id, RichText::from_markup(message));
                    } else {
                        tree.set_text(id, message);
                    }
                }
                app.rebuild_and_render();
            });
        }
    }

    /// Open a browser-host dialog when an actionable canvas Button is
    /// activated, and restore canvas keyboard focus when the dialog closes.
    pub fn attach_browser_dialog(
        &self,
        trigger: NodeId,
        dialog: WebDialog,
    ) -> Result<(), CanvasError> {
        let owner = Rc::downgrade(&self.inner);
        CanvasApp::update(&self.inner, |app| {
            if !matches!(
                app.core.tree().get(trigger).map(|node| &node.kind),
                Some(NodeKind::Button(props)) if !props.disabled && props.on_press.is_some()
            ) || super::links::control_link(app.core.tree(), trigger).is_some()
            {
                return Err(CanvasError(
                    "a browser dialog needs an actionable canvas Button trigger".into(),
                ));
            }
            dialog.on_close(move |_| {
                if let Some(app) = owner.upgrade() {
                    CanvasApp::tab_to(&app, trigger);
                }
            });
            app.browser_dialogs.insert(trigger, Rc::new(dialog));
            Ok(())
        })
    }
}

impl CanvasApp {
    pub(super) fn sync_date_picker_for_focused_input(&self) {
        if let Some(focused) = self.interaction.focused_node {
            self.sync_date_picker_for_input(focused);
        }
    }

    pub(super) fn sync_date_picker_for_input(&self, input: NodeId) {
        let Some(picker) = self
            .browser_date_pickers
            .values()
            .find(|picker| picker.input == Some(input))
        else {
            return;
        };
        let Some(NodeKind::TextField(field)) = self.core.tree().get(input).map(|node| &node.kind)
        else {
            return;
        };
        let value = field.value.clone();
        let update = Rc::clone(&picker.before_open);
        wasm_bindgen_futures::spawn_local(async move { update(Some(value)) });
    }

    pub(super) fn open_date_picker_for_focused_input(&self) -> bool {
        let Some(focused) = self.interaction.focused_node else {
            return false;
        };
        if let Some((&trigger, _)) = self
            .browser_date_pickers
            .iter()
            .find(|(_, picker)| picker.input == Some(focused))
        {
            self.open_browser_date_picker(trigger);
            return true;
        }
        false
    }

    pub(super) fn open_browser_date_picker(&self, trigger: NodeId) {
        let Some(binding) = self.browser_date_pickers.get(&trigger) else {
            return;
        };
        let Some(rect) = self
            .layouts
            .iter()
            .find(|layout| layout.node == trigger)
            .map(|layout| layout.rect)
        else {
            return;
        };
        let bounds = self.canvas.get_bounding_client_rect();
        let value = binding
            .input
            .and_then(|id| self.core.tree().get(id))
            .and_then(|node| match &node.kind {
                NodeKind::TextField(field) => Some(field.value.clone()),
                _ => None,
            });
        let picker = Rc::clone(&binding.picker);
        let before_open = Rc::clone(&binding.before_open);
        wasm_bindgen_futures::spawn_local(async move {
            let anchor = picker.trigger_element();
            stand_anchor(&anchor, &bounds, rect);
            if picker.is_open() {
                let _ = picker.close();
            } else {
                before_open(value);
                let _ = picker.open();
            }
        });
    }

    /// Keep open pickers at their painted triggers, which move with the page,
    /// with a painted scroll area and with the layout.
    pub(super) fn follow_browser_date_pickers(&self) {
        if self.browser_date_pickers.is_empty() {
            return;
        }
        let bounds = self.canvas.get_bounding_client_rect();
        for (trigger, binding) in &self.browser_date_pickers {
            let Some(layout) = self.layouts.iter().find(|layout| layout.node == *trigger) else {
                continue;
            };
            let rect = layout.rect;
            binding
                .picker
                .follow_anchor(|anchor| stand_anchor(anchor, &bounds, rect));
        }
    }

    pub(super) fn open_browser_dialog(&self, trigger: NodeId) {
        let Some(dialog) = self.browser_dialogs.get(&trigger).cloned() else {
            return;
        };
        let viewport = self.visible_viewport();
        let bounds = self.canvas.get_bounding_client_rect();
        let center = bounds.top() + f64::from(viewport.center().y);
        let height = (viewport.size.height - 32.0).max(0.0);
        let canvas = self.canvas.clone().unchecked_into::<HtmlElement>();
        // Showing a modal moves the DOM focus. Release the CanvasApp
        // borrow before its blur listener can run.
        wasm_bindgen_futures::spawn_local(async move {
            if height > 0.0 {
                let element = dialog.element();
                let style = element.style();
                let _ = style.set_property("position", "fixed");
                let _ = style.set_property("inset", &format!("{center}px 0 auto"));
                let _ = style.set_property("margin", "0 auto");
                let _ = style.set_property("transform", "translateY(-50%)");
                let _ = style.set_property("max-height", &format!("{height}px"));
            }
            let _ = dialog.open_from(&canvas);
        });
    }

    fn attachment_group_over(&self, cursor: Point) -> Option<NodeId> {
        self.layouts.iter().rev().find_map(|layout| {
            (rect_contains(layout.rect, cursor)
                && self.overlay_hit_allowed(layout.node, cursor)
                && self.attachment_track(layout.node).is_some())
            .then_some(layout.node)
        })
    }

    fn attachment_track(&self, group: NodeId) -> Option<(Rect, f32, f32, bool)> {
        let node = self.core.tree().get(group)?;
        if !is_group(&node.class) {
            return None;
        }
        let rect = self
            .layouts
            .iter()
            .find(|layout| layout.node == group)?
            .rect;
        let max = (self.scroll_content_lens.get(&group)? - rect.size.width).max(0.0);
        let offset = self
            .interaction
            .scroll_offsets
            .get(&group)
            .copied()
            .unwrap_or_default();
        let rtl = self.core.tree().direction(group) == mikui_runtime::Direction::Rtl;
        (max > 0.0).then_some((rect, offset, max, rtl))
    }

    fn attachment_offset(&mut self, group: NodeId, logical_direction: f32, edge: bool) -> bool {
        let Some((rect, offset, max, rtl)) = self.attachment_track(group) else {
            return false;
        };
        let free = self
            .core
            .tree()
            .get(group)
            .is_some_and(|node| node.class.scrolls_horizontally());
        let target = if free && !edge {
            (offset + logical_direction * 64.0).clamp(0.0, max)
        } else if edge {
            if logical_direction > 0.0 {
                max
            } else {
                0.0
            }
        } else {
            let mut candidate = if logical_direction > 0.0 { max } else { 0.0 };
            if let Some(node) = self.core.tree().get(group) {
                for child in &node.children {
                    if let Some(bounds) = self.layouts.iter().find(|layout| layout.node == *child) {
                        let shift = inline_start(bounds.rect, rect, rtl);
                        let snap = (offset + shift).clamp(0.0, max);
                        if logical_direction > 0.0 && snap > offset + 0.5 {
                            candidate = candidate.min(snap);
                        } else if logical_direction < 0.0 && snap < offset - 0.5 {
                            candidate = candidate.max(snap);
                        }
                    }
                }
            }
            candidate
        };
        if (target - offset).abs() <= 0.5 {
            return false;
        }
        self.interaction.scroll_offsets.insert(group, target);
        true
    }

    /// How far what `target` shows moved on the screen, if a row scrolled.
    pub(super) fn reveal_attachment_child(&mut self, target: NodeId) -> Option<f32> {
        let tree = self.core.tree();
        let mut child = target;
        while let Some(parent) = tree.get(child).and_then(|node| node.parent) {
            if let Some((rect, offset, max, rtl)) = self.attachment_track(parent) {
                let reveal = if tree
                    .get(parent)
                    .is_some_and(|n| n.class.scrolls_horizontally())
                {
                    target
                } else {
                    child
                };
                if let Some(bounds) = self.layouts.iter().find(|layout| layout.node == reveal) {
                    let shift = inline_start(bounds.rect, rect, rtl);
                    if shift < -0.5 || shift + bounds.rect.size.width > rect.size.width + 0.5 {
                        let position = (offset + shift).clamp(0.0, max);
                        if (position - offset).abs() > 0.5 {
                            self.interaction.scroll_offsets.insert(parent, position);
                            let moved = position - offset;
                            return Some(if rtl { moved } else { -moved });
                        }
                    }
                }
            }
            child = parent;
        }
        None
    }

    pub(super) fn handle_attachment_key(&mut self, key: &str) -> bool {
        let Some(group) = self.interaction.focused_node else {
            return false;
        };
        let Some((_, _, _, rtl)) = self.attachment_track(group) else {
            return false;
        };
        let logical_direction = match key {
            "ArrowLeft" if rtl => 1.0,
            "ArrowRight" if !rtl => 1.0,
            "ArrowRight" | "ArrowLeft" | "Home" => -1.0,
            "End" => 1.0,
            _ => return false,
        };
        if self.attachment_offset(group, logical_direction, matches!(key, "Home" | "End")) {
            self.rebuild_and_render();
        }
        true
    }
}

pub(super) fn wheel_event(owner: &Rc<RefCell<CanvasApp>>, event: &WheelEvent) -> bool {
    let (left, top, dpr) = canvas_origin(owner);
    let cursor = Point::new(
        (f64::from(event.client_x()) - left) as f32,
        (f64::from(event.client_y()) - top) as f32,
    );
    let (dx, dy) = (event.delta_x(), event.delta_y());
    CanvasApp::update(owner, |app| {
        app.reveal.pointer();
        if app.confirm_dialog.is_open() {
            return true;
        }
        let horizontal = if event.shift_key() && dx == 0.0 {
            dy
        } else {
            dx
        };
        let over_area = app.wheel_over_drawn_area(cursor);
        // Ctrl zooms the page: nothing in an area moves.
        if event.ctrl_key() && over_area {
            return false;
        }
        // Over a bar, nothing that lies under it takes the wheel.
        let on_bar = app.bar_under(cursor).is_some();
        if !on_bar
            && app.scroll_preformatted(cursor, horizontal, if event.shift_key() { 0.0 } else { dy })
        {
            return true;
        }
        if !on_bar && horizontal != 0.0 && (event.shift_key() || dx.abs() >= dy.abs()) {
            if let Some(group) = app.attachment_group_over(cursor) {
                let rtl = app.core.tree().direction(group) == mikui_runtime::Direction::Rtl;
                let direction = horizontal.signum() as f32 * if rtl { -1.0 } else { 1.0 };
                if app.attachment_offset(group, direction, false) {
                    app.rebuild_and_render();
                    return true;
                }
            }
        }
        app.on_wheel(
            f64::from(cursor.x) * dpr,
            f64::from(cursor.y) * dpr,
            dx,
            dy,
            event.delta_mode(),
            event.shift_key(),
        )
    })
}

fn inline_start(child: Rect, track: Rect, rtl: bool) -> f32 {
    if rtl {
        track.origin.x + track.size.width - child.origin.x - child.size.width
    } else {
        child.origin.x - track.origin.x
    }
}
