//! Optional controls for reopening a saved transcript or revealing earlier messages.
use super::{
    glyph, part, recipe, AppTree, Button, ButtonIconPosition, ButtonSize, ButtonVariant,
    ClassParseError, ElementAttributes, Glyph, LowerToTree, LoweringRegistry, Model, NodeId,
    Position, ScrollWake, TextVariant, ViewGeometry,
};
use crate::components::{
    overlay,
    view::set_visible,
    view_input::{DelayedTick, ViewEvent, ViewInput},
    Tooltip,
};
use crate::headless::message_scroller::{status_semantics, History};
use mikui_runtime::{
    view_geometry::{CenterInline, EdgeOverlay},
    Direction,
};
use std::{cell::RefCell, rc::Rc, time::Duration};

#[derive(Clone)]
pub(super) struct Controller {
    pub model: Rc<RefCell<Model>>,
    pub wake: ScrollWake,
}
impl PartialEq for Controller {
    fn eq(&self, other: &Self) -> bool {
        Rc::ptr_eq(&self.model, &other.model)
    }
}

pub(super) fn binding(
    root: NodeId,
    controls: Vec<NodeId>,
    outputs: Vec<NodeId>,
    handle: fn(&mut AppTree, NodeId, ViewEvent<'_>, f32) -> bool,
) -> ViewInput {
    ViewInput {
        controls,
        outputs,
        focus: None,
        interactive: Vec::new(),
        interval: None,
        swipe_surface: None,
        drag_surface: None,
        observe_children: root,
        projected_width: None,
        projected_children: Vec::new(),
        handle,
    }
}

pub(super) fn position_tabs(
    tree: &mut AppTree,
    footer: NodeId,
    controller: Controller,
) -> Result<(), ClassParseError> {
    let list = tree.push_view(footer, recipe::TAB_LIST)?;
    tree.set_presentation(
        list,
        ElementAttributes(vec![
            ("data-slot", "tabs-list".into()),
            ("role", "tablist".into()),
            ("aria-label", "Opening position".into()),
        ]),
    );
    tree.set_presentation(
        list,
        ViewGeometry {
            equal_children: true,
            padding: Some(recipe::TAB_INSET),
            height: Some(recipe::TAB_HEIGHT),
            full_width: true,
            ..Default::default()
        },
    );
    tree.set_presentation(list, recipe::TRACK);
    let mut controls = vec![];
    for (_, label) in Position::OPTIONS {
        let control = tree.push_view(list, recipe::TAB)?;
        tree.set_presentation(
            control,
            ViewGeometry {
                fill: true,
                height: Some(recipe::TAB_HEIGHT - 2 * recipe::TAB_INSET),
                ..Default::default()
            },
        );
        tree.push_text(control, label, TextVariant::Body, recipe::TAB_TEXT)?;
        controls.push(control);
    }
    let position = controller.model.borrow().opening_position();
    let mut input = binding(list, controls.clone(), controls.clone(), position_input);
    input.interactive = controls;
    set_selection(tree, &mut input, position);
    tree.set_binding(list, controller);
    tree.set_binding(list, input);
    tree.declare_ids::<ViewInput>(list);
    Ok(())
}

fn set_selection(tree: &mut AppTree, input: &mut ViewInput, position: Position) {
    for (&id, (value, label)) in input.controls.iter().zip(Position::OPTIONS) {
        let selected = position == value;
        if selected {
            input.focus = Some(id);
        }
        tree.set_presentation(id, recipe::tab(selected));
        let (rest, hover) = recipe::tab_text(selected);
        tree.set_presentation(id, rest);
        tree.set_presentation(id, hover);
        tree.set_presentation(
            id,
            ElementAttributes(vec![
                ("data-slot", "tabs-trigger".into()),
                ("role", "tab".into()),
                ("aria-label", label.into()),
                ("aria-selected", selected.to_string()),
                ("tabindex", if selected { "0" } else { "-1" }.into()),
            ]),
        );
    }
}

fn position_input(tree: &mut AppTree, root: NodeId, event: ViewEvent<'_>, _: f32) -> bool {
    let Some(mut input) = tree.binding::<ViewInput>(root).cloned() else {
        return false;
    };
    let Some(controller) = tree.binding::<Controller>(root).cloned() else {
        return false;
    };
    let mut model = controller.model.borrow_mut();
    match event {
        ViewEvent::Activate(id) | ViewEvent::Key(id, "Enter" | " ") => {
            let Some(index) = input.controls.iter().position(|&control| control == id) else {
                return false;
            };
            model.select_opening_position(Position::OPTIONS[index].0);
        }
        ViewEvent::Key(id, key)
            if Some(id) == input.focus
                && model.opening_key(key, tree.direction(root) == Direction::Rtl) => {}
        _ => return false,
    }
    let position = model.opening_position();
    drop(model);
    set_selection(tree, &mut input, position);
    tree.set_binding(root, input);
    tree.declare_ids::<ViewInput>(root);
    controller.wake.request();
    true
}

#[derive(Clone, PartialEq)]
struct HistoryParts {
    history: History,
    controller: Controller,
    older: Vec<NodeId>,
    reset: NodeId,
    load: NodeId,
    notice: Option<Notice>,
}

pub(super) fn reset_button(
    tree: &mut AppTree,
    header: NodeId,
    registry: &LoweringRegistry,
    name: &str,
    tooltip: bool,
) -> Result<NodeId, ClassParseError> {
    let button = Button::new("")
        .accessible_name(name)
        .size(ButtonSize::Icon)
        .icon(ButtonIconPosition::Start, glyph(Glyph::Reset))
        .rounded(tooltip)
        .variant(ButtonVariant::Outline)
        .on_press(|| {});
    let reset = if tooltip {
        let wrapper =
            Tooltip::description(button, "Reset").lower_to_tree(tree, header, registry)?;
        overlay::parts(tree, wrapper)
            .expect("description owns button and panel")
            .0
    } else {
        registry.lower_boxed(Box::new(button), tree, header)?
    };
    tree.set_button_state(reset, "", true);
    Ok(reset)
}

#[derive(Clone, PartialEq)]
pub(super) struct Notice {
    region: NodeId,
    surface: NodeId,
    title: (NodeId, String),
    description: (NodeId, String),
}
impl Notice {
    fn present(&self, tree: &mut AppTree, visible: bool) {
        set_visible(tree, self.surface, visible);
        for (id, text) in [&self.title, &self.description] {
            tree.set_text(*id, if visible { text.as_str() } else { "" });
        }
        let name = if visible {
            format!("{}. {}", self.title.1, self.description.1)
        } else {
            String::new()
        };
        tree.set_presentation(self.region, status_semantics(&name));
    }
}

pub(super) fn notice(
    tree: &mut AppTree,
    parent: NodeId,
    title: String,
    description: String,
) -> Result<Notice, ClassParseError> {
    tree.set_presentation(
        parent,
        EdgeOverlay {
            inline_end: false,
            block_start: true,
            inset: 0.,
            outside: 1.,
        },
    );
    // Keep an empty live region mounted between announcements. Only the
    // visual surface collapses, and the text nodes receive fresh content.
    let overlay = tree.push_view(parent, recipe::COLUMN)?;
    tree.set_presentation(overlay, CenterInline);
    tree.set_presentation(overlay, crate::components::view_input::PointerTransparent);
    let region = tree.push_view(overlay, recipe::COLUMN)?;
    // Reserve fixed space below feedback so wrapping grows upward one line
    // at a time without also multiplying the offset by the line count.
    super::rule(tree, overlay, recipe::NOTICE_BOTTOM_INSET)?;
    tree.set_presentation(
        region,
        ElementAttributes(vec![
            ("data-slot", "message-scroller-notice".into()),
            ("role", "status".into()),
            ("aria-live", "polite".into()),
            ("aria-atomic", "true".into()),
        ]),
    );
    let notice = tree.push_view(region, recipe::NOTICE)?;
    tree.set_presentation(notice, recipe::NOTICE_SURFACE);
    tree.set_presentation(
        notice,
        ViewGeometry {
            padding: Some(recipe::NOTICE_PADDING),
            full_width: true,
            ..Default::default()
        },
    );
    let notice = Notice {
        region,
        surface: notice,
        title: (
            tree.push_text(notice, "", TextVariant::Body, recipe::NOTICE_TITLE)?,
            title,
        ),
        description: (
            tree.push_text(notice, "", TextVariant::Body, recipe::NOTICE_DESCRIPTION)?,
            description,
        ),
    };
    notice.present(tree, false);
    Ok(notice)
}

pub(super) struct HistoryControls {
    pub history: History,
    pub reset: NodeId,
    pub notice: Option<Notice>,
    pub hint: Option<String>,
}
impl HistoryControls {
    pub fn mount(
        self,
        tree: &mut AppTree,
        root: NodeId,
        footer: NodeId,
        items: &[NodeId],
        controller: Controller,
        registry: &LoweringRegistry,
    ) -> Result<(), ClassParseError> {
        let load = Button::new(if self.history.can_load_older() {
            "Load History"
        } else {
            "History Loaded"
        })
        .variant(ButtonVariant::Secondary)
        .rounded(true)
        .size(ButtonSize::Default)
        .full_width(true)
        .disabled(!self.history.can_load_older())
        .on_press(|| {})
        .lower_to_tree(tree, footer, registry)?;
        part(tree, load, "message-scroller-load");
        if let Some(hint) = self.hint {
            tree.push_text(footer, hint, TextVariant::Body, recipe::HINT)?;
        }
        let older = items[..self.history.visible_range().start].to_vec();
        let mut outputs = older.clone();
        for &id in &older {
            set_visible(tree, id, false);
        }
        outputs.extend([self.reset, load]);
        if let Some(notice) = &self.notice {
            outputs.extend([
                notice.region,
                notice.surface,
                notice.title.0,
                notice.description.0,
            ]);
        }
        tree.set_binding(
            root,
            binding(root, vec![self.reset, load], outputs, history_input),
        );
        tree.set_binding(
            root,
            HistoryParts {
                history: self.history,
                controller,
                older,
                reset: self.reset,
                load,
                notice: self.notice,
            },
        );
        Ok(())
    }
}

fn history_input(tree: &mut AppTree, root: NodeId, event: ViewEvent<'_>, _: f32) -> bool {
    let Some(mut parts) = tree.binding::<HistoryParts>(root).cloned() else {
        return false;
    };
    match event {
        ViewEvent::Activate(id) if id == parts.load && parts.history.load_older() => {
            if let Some(notice) = &parts.notice {
                notice.present(tree, true);
                DelayedTick::request(tree, root, Duration::from_secs(4));
            }
        }
        ViewEvent::Activate(id) if id == parts.reset && parts.history.reset() => {
            parts.controller.model.borrow_mut().scroll_to_start();
            if let Some(notice) = &parts.notice {
                notice.present(tree, false);
            }
        }
        ViewEvent::Tick => {
            if let Some(notice) = &parts.notice {
                notice.present(tree, false);
                return true;
            }
            return false;
        }
        _ => return false,
    }
    let loaded = parts.history.can_reset();
    for &id in &parts.older {
        set_visible(tree, id, loaded);
    }
    tree.set_button_state(parts.reset, "", !loaded);
    tree.set_button_state(
        parts.load,
        if loaded {
            "History Loaded"
        } else {
            "Load History"
        },
        !parts.history.can_load_older(),
    );
    parts.controller.wake.request();
    tree.set_binding(root, parts);
    true
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::components::{
        scroll_projection::{ScrollProjection, ScrollSample},
        MessageScroller, Mikui, Text,
    };
    #[test]
    fn history_preserves_reader_and_rejects_stale_notice_timers() {
        let mut app = Mikui::new().child(
            MessageScroller::new("Thread", "")
                .history(2)
                .history_notice("History loaded", "Scroll up")
                .item("one", Text::new("One"))
                .item("two", Text::new("Two"))
                .item("three", Text::new("Three")),
        );
        let tree = app.tree_mut();
        let root = tree
            .nodes()
            .find(|node| tree.binding::<HistoryParts>(node.id).is_some())
            .unwrap()
            .id;
        let parts = tree.binding::<HistoryParts>(root).unwrap().clone();
        let projection = tree.binding::<ScrollProjection>(root).unwrap().clone();
        let observe = |tree: &mut AppTree, offset, loaded| {
            projection
                .observe(
                    tree,
                    ScrollSample {
                        offset,
                        viewport: 100.,
                        width: 320.,
                        extent: if loaded { 300. } else { 200. },
                        bounds: if loaded {
                            vec![(0., 100.), (100., 100.), (200., 100.)]
                        } else {
                            vec![(0., 0.), (0., 100.), (100., 100.)]
                        },
                    },
                )
                .target
        };
        let click =
            |tree: &mut AppTree, id| ViewInput::dispatch(tree, root, ViewEvent::Activate(id), 320.);
        assert!(tree.get(parts.older[0]).unwrap().resolved.hidden);
        assert_eq!(observe(tree, 0., false), Some(100.));
        observe(tree, 30., false);
        assert!(!click(tree, parts.reset));
        assert!(click(tree, parts.load));
        assert!(!click(tree, parts.load));
        assert_eq!(observe(tree, 30., true), Some(130.));
        let ticket = DelayedTick::take(tree, root).unwrap();
        assert!(DelayedTick::take(tree, root).is_none());
        assert!(click(tree, parts.reset));
        assert_eq!(observe(tree, 100., false), Some(0.));
        assert!(click(tree, parts.load));
        assert!(!ticket.current(tree, root));
        let notice = parts.notice.unwrap().surface;
        assert!(!tree.get(notice).unwrap().resolved.hidden);
        assert!(ViewInput::dispatch(tree, root, ViewEvent::Tick, 320.));
        assert!(tree.get(notice).unwrap().resolved.hidden);
    }
}
