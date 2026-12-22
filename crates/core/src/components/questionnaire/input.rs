//! Bind the headless navigation model to an editor and the named controls.
use super::{Binding, Form, QuestionnaireLayout as Layout, ViewResponse};
use crate::{
    components::{
        overlay, select,
        view_input::{DelayedTick, ViewEvent},
    },
    headless::questionnaire::{Focus, Outcome, Shortcuts},
};
use mikui_runtime::{AppTree, Direction, NodeId, NodeKind};
use mikui_style::questionnaire as style;
use std::time::Duration;

pub(super) fn initialize(tree: &mut AppTree, root: NodeId) {
    if let Some(binding) = tree.binding::<Binding>(root).cloned() {
        let mut form = binding.0.borrow_mut();
        let outcome = form.model.reset();
        if let Some(item) = outcome.requested_item {
            form.accept_step(item);
        }
        form.project(tree);
    }
}

pub(super) fn refresh(tree: &mut AppTree, root: NodeId) -> Option<()> {
    let binding = tree.binding::<Binding>(root)?.clone();
    let mut form = binding.0.borrow_mut();
    if form.read_values(tree) {
        form.project(tree);
        Some(())
    } else {
        None
    }
}

impl Form {
    fn accept_step(&mut self, name: String) -> Outcome {
        if let Some(item) = &self.options.item {
            (item.change)(&name);
            self.model.set_active(&(item.read)())
        } else {
            self.model.set_active(&name)
        }
    }

    fn read_values(&mut self, tree: &AppTree) -> bool {
        let mut changed = false;
        if let Some(item) = &self.options.item {
            let name = (item.read)();
            if self
                .model
                .active()
                .is_none_or(|i| self.model.items()[i].name != name)
            {
                changed = self.model.set_active(&name).changed;
            }
        }
        if let Some(NodeKind::Custom { props, .. }) = self
            .parts
            .picker
            .and_then(|id| tree.get(id))
            .map(|n| &n.kind)
        {
            let mode = match select::selected_value(props) {
                Some("numbers") => Shortcuts::Numbers,
                Some("letters") => Shortcuts::Letters,
                _ => Shortcuts::None,
            };
            if mode != self.model.shortcuts_mode() {
                changed |= self.model.set_shortcuts(mode).changed;
            }
        }
        if let Some(i) = self.model.active() {
            if let Some(NodeKind::TextField(field)) = self.parts.items[i]
                .editor
                .and_then(|id| tree.get(id))
                .map(|n| &n.kind)
            {
                if self.model.input(i) != Some(field.value.as_str()) {
                    changed |= self.model.edit(&field.value).changed;
                }
            }
        }
        changed
    }
    fn focus(&self, focus: Focus) -> Option<NodeId> {
        match focus {
            Focus::Item(i) => Some(self.parts.items.get(i)?.group),
            Focus::Choice { item, choice } => {
                Some(self.parts.items.get(item)?.choices.get(choice)?.row)
            }
            Focus::Input(i) => self.parts.items.get(i)?.editor,
        }
    }
    fn activate(&mut self, id: NodeId, response: &ViewResponse) -> Outcome {
        let parts = &self.parts;
        if id == parts.next {
            return self.model.next_item();
        }
        if id == parts.previous {
            return self.model.previous();
        }
        if id == parts.submit {
            return self.model.submit();
        }
        if Some(id) == parts.skip {
            return self.model.skip();
        }
        if Some(id) == parts.reset {
            if let Some(cb) = self.options.on_reset.clone() {
                response.notify(move || cb());
            }
            return self.model.reset();
        }
        if let Some(i) = self.model.active() {
            if let Some(j) = parts.items[i].choices.iter().position(|c| c.row == id) {
                let result = self.model.select(j);
                if result.handled {
                    response.focus(id);
                }
                return result;
            }
        }
        Outcome::default()
    }
    fn key(&mut self, id: NodeId, key: &str, rtl: bool) -> Outcome {
        let Some(i) = self.model.active() else {
            return Outcome::default();
        };
        let q = &self.parts.items[i];
        let choice = q.choices.iter().position(|c| c.row == id);
        let editor = Some(id) == q.editor;
        // Footer actions share the form shortcuts. Native Enter and Space
        // still reach the buttons because neither is an answer there.
        self.model.key(key, choice, editor, rtl)
    }
    fn complete(&mut self, tree: &mut AppTree, response: &ViewResponse, mut result: Outcome) {
        if let Some(submission) = result.submission.take() {
            if let Some(issue) = self.options.validate.as_ref().and_then(|f| f(&submission)) {
                result = self.model.set_errors([issue]);
            } else {
                if let Some(cb) = self.options.on_submit.clone() {
                    let mode = self.model.shortcuts_mode();
                    response.notify(move || cb(&submission, mode));
                }
                if let Some(panel) = self.parts.panel {
                    if overlay::modal_panel(tree) == Some(panel) {
                        if let Some(trigger) = overlay::dismiss(tree, false) {
                            response.overlay_changed();
                            response.focus(trigger);
                        }
                    }
                    self.model.reset();
                }
            }
        }
        if let Some(name) = result.requested_item {
            result = self.accept_step(name);
        }
        if let Some(id) = result.focus.and_then(|focus| self.focus(focus)) {
            response.focus(id);
        }
    }
}

pub(super) fn consume_repeat(tree: &AppTree, root: NodeId, target: NodeId, key: &str) -> bool {
    let Some(binding) = tree.binding::<Binding>(root) else {
        return false;
    };
    let form = binding.0.borrow();
    let Some(item) = form.model.active() else {
        return false;
    };
    let parts = &form.parts.items[item];
    form.model.consume_repeat(
        key,
        parts.choices.iter().any(|c| c.row == target),
        parts.editor == Some(target),
    )
}

pub(super) fn handle(tree: &mut AppTree, root: NodeId, event: ViewEvent<'_>, width: f32) -> bool {
    let Some(binding) = tree.binding::<Binding>(root).cloned() else {
        return false;
    };
    let Some(response) = tree.binding::<ViewResponse>(root).cloned() else {
        return false;
    };
    let mut form = binding.0.borrow_mut();
    form.width = width;
    let previous = form.model.active();
    let edited = form.read_values(tree);
    let outcome = match event {
        ViewEvent::Resize => {
            form.project(tree);
            return true;
        }
        ViewEvent::Tick => {
            let elapsed = tree
                .binding::<DelayedTick>(root)
                .map_or(style::FRAME, DelayedTick::elapsed);
            form.elapsed = if crate::animation::reduced_motion() {
                style::DURATION
            } else {
                form.elapsed.saturating_add(elapsed)
            };
            if form.elapsed < style::DURATION {
                DelayedTick::continue_after(tree, root, style::FRAME);
            }
            form.project(tree);
            return true;
        }
        ViewEvent::Activate(id) | ViewEvent::Key(id, _) => {
            if tree.inherits_disabled(id)
                || tree.is_hidden_at_viewport(id, width)
                || matches!(tree.get(id).map(|n| &n.kind), Some(NodeKind::Button(button)) if button.disabled)
            {
                return false;
            }
            if let ViewEvent::Key(_, key) = event {
                form.key(id, key, tree.direction(id) == Direction::Rtl)
            } else {
                form.activate(id, &response)
            }
        }
        _ => return false,
    };
    if !outcome.handled {
        if edited {
            form.project(tree);
        }
        return false;
    }
    form.complete(tree, &response, outcome);
    if previous != form.model.active() && form.options.layout == Layout::Animated {
        if crate::animation::reduced_motion() {
            form.elapsed = style::DURATION;
        } else {
            form.elapsed = Duration::ZERO;
            DelayedTick::request_passive(tree, root, style::FRAME);
        }
    }
    form.project(tree);
    true
}
