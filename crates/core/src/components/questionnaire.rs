//! A multi-step form projected onto ordinary views, editors and buttons.
//! Application data and callbacks are separate from the retained input model.
mod input;
mod parts;
#[cfg(test)]
mod tests;

use super::{
    view_input::{ViewInput, ViewResponse},
    Component, LowerToTree, LoweringRegistry, ViewUpdate,
};
use crate::headless::questionnaire::{Item, Questionnaire as Model, Shortcuts, Submission};
use mikui_runtime::{AppTree, ClassParseError, NodeId};
use std::cell::RefCell;
use std::rc::Rc;
use std::time::Duration;

#[derive(Clone, Copy, PartialEq, Eq, Default)]
pub enum QuestionnaireLayout {
    #[default]
    Standard,
    Card,
    Dialog,
    Animated,
    CompactProgress,
    Steps,
    ShortcutPicker,
    Checkpoints,
}
type Submit = Rc<dyn Fn(&Submission, Shortcuts)>;
type Validator = Rc<dyn Fn(&Submission) -> Option<(String, String)>>;

#[derive(Clone)]
struct ControlledItem {
    read: Rc<dyn Fn() -> String>,
    change: Rc<dyn Fn(&str)>,
}

#[derive(Clone, Default)]
struct Options {
    layout: QuestionnaireLayout,
    item: Option<ControlledItem>,
    secondary_next: bool,
    skip_action: bool,
    checkpoints: Vec<(String, String)>,
    reset_label: Option<String>,
    submit_label: String,
    trigger_label: String,
    cancel_label: String,
    on_submit: Option<Submit>,
    on_reset: Option<Rc<dyn Fn()>>,
    validate: Option<Validator>,
}

pub struct Questionnaire {
    model: Model,
    options: Options,
    origin: crate::origin::Origin,
}

impl Questionnaire {
    #[cfg_attr(debug_assertions, track_caller)]
    pub fn new(items: Vec<Item>) -> Self {
        Self {
            origin: crate::origin::Origin::caller(),
            model: Model::new(items),
            options: Options {
                submit_label: "Submit".into(),
                trigger_label: "Open".into(),
                cancel_label: "Cancel".into(),
                ..Default::default()
            },
        }
    }
    pub fn default_item(mut self, name: impl Into<String>) -> Self {
        self.model = self.model.default_item(name);
        self
    }
    pub fn shortcuts(mut self, mode: Shortcuts) -> Self {
        self.model = self.model.shortcuts(mode);
        self
    }
    pub fn controlled(mut self, controlled: bool) -> Self {
        self.options.item = None;
        self.model = self.model.controlled(controlled);
        self
    }
    /// Hand step selection to the caller. Read back the accepted name after
    /// each navigation request, so the owner can refuse or redirect a step.
    /// These callbacks run synchronously and should only read or set host state.
    pub fn controlled_item(
        mut self,
        item: impl Fn() -> String + 'static,
        on_item_change: impl Fn(&str) + 'static,
    ) -> Self {
        self.model = self.model.controlled(true);
        self.model.set_active(&item());
        self.options.item = Some(ControlledItem {
            read: Rc::new(item),
            change: Rc::new(on_item_change),
        });
        self
    }
    pub fn require_answer_to_navigate(mut self, value: bool) -> Self {
        self.model = self.model.require_answer_to_navigate(value);
        self
    }
    pub fn layout(mut self, value: QuestionnaireLayout) -> Self {
        self.options.layout = value;
        self
    }
    pub fn checkpoints(mut self, values: &[(&str, &str)]) -> Self {
        self.options.checkpoints = values
            .iter()
            .map(|(k, v)| (k.to_string(), v.to_string()))
            .collect();
        self
    }
    pub fn secondary_next(mut self, value: bool) -> Self {
        self.options.secondary_next = value;
        self
    }
    pub fn skip_action(mut self, value: bool) -> Self {
        self.options.skip_action = value;
        self
    }
    pub fn reset_label(mut self, label: impl Into<String>) -> Self {
        self.options.reset_label = Some(label.into());
        self
    }
    pub fn submit_label(mut self, label: impl Into<String>) -> Self {
        self.options.submit_label = label.into();
        self
    }
    pub fn trigger_label(mut self, label: impl Into<String>) -> Self {
        self.options.trigger_label = label.into();
        self
    }
    pub fn cancel_label(mut self, label: impl Into<String>) -> Self {
        self.options.cancel_label = label.into();
        self
    }
    pub fn on_reset(mut self, handler: impl Fn() + 'static) -> Self {
        self.options.on_reset = Some(Rc::new(handler));
        self
    }
    pub fn on_submit(mut self, handler: impl Fn(&Submission, Shortcuts) + 'static) -> Self {
        self.options.on_submit = Some(Rc::new(handler));
        self
    }
    pub fn validate(
        mut self,
        handler: impl Fn(&Submission) -> Option<(String, String)> + 'static,
    ) -> Self {
        self.options.validate = Some(Rc::new(handler));
        self
    }
}

struct Form {
    model: Model,
    options: Options,
    parts: parts::Parts,
    width: f32,
    elapsed: Duration,
}
#[derive(Clone)]
struct Binding(Rc<RefCell<Form>>);
impl PartialEq for Binding {
    fn eq(&self, other: &Self) -> bool {
        Rc::ptr_eq(&self.0, &other.0)
    }
}
impl Component for Questionnaire {}
impl LowerToTree for Questionnaire {
    fn lower_to_tree(
        &mut self,
        tree: &mut AppTree,
        parent: NodeId,
        registry: &LoweringRegistry,
    ) -> Result<NodeId, ClassParseError> {
        let _origin = self.origin.enter();
        let (root, parts) = parts::lower(tree, parent, registry, &self.model, &self.options)?;
        let controls = parts.controls();
        let interactive = parts.interactive();
        let outputs = parts.outputs();
        let form = Form {
            model: self.model.clone(),
            options: self.options.clone(),
            parts,
            width: 0.,
            elapsed: mikui_style::questionnaire::DURATION,
        };
        form.project(tree);
        tree.set_binding(root, Binding(Rc::new(RefCell::new(form))));
        tree.set_binding(root, ViewResponse::default());
        tree.set_binding(root, super::view_input::RepeatPolicy(input::consume_repeat));
        tree.set_binding(root, ViewUpdate::new(input::refresh, outputs.clone()));
        tree.set_binding(
            root,
            ViewInput {
                controls,
                interactive,
                outputs,
                focus: None,
                interval: None,
                drag_surface: None,
                swipe_surface: None,
                observe_children: root,
                projected_width: None,
                projected_children: vec![],
                handle: input::handle,
            },
        );
        tree.declare_ids::<crate::components::view_input::ViewInput>(root);
        Ok(root)
    }
}
