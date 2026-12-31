//! Local submission scope over ordinary views, editors and buttons.

use super::{
    field::{field_geometry, FieldWidth},
    Component, LowerToTree, LoweringRegistry, View,
};
use crate::headless::form::Role;
use mikui_runtime::{AppTree, ClassParseError, NodeId};

/// A form with a local callback. Web hosts keep submission on the current
/// page. Use a [submit button](super::Button::submit) inside its content.
/// So far the form is sent only on the Web (#1447); elsewhere use
/// [`Button::on_press`](super::Button::on_press).
pub struct Form {
    content: View,
    width: Option<FieldWidth>,
    submit: Option<Box<dyn Fn()>>,
    origin: crate::origin::Origin,
}

impl Form {
    #[cfg_attr(debug_assertions, track_caller)]
    pub fn new(content: impl Component + 'static) -> Self {
        Self {
            origin: crate::origin::Origin::caller(),
            content: View::new()
                .class(mikui_style::field::field().form)
                .child(content),
            submit: None,
            width: None,
        }
    }

    pub fn width(mut self, width: FieldWidth) -> Self {
        self.width = Some(width);
        self
    }

    pub fn on_submit(mut self, callback: impl Fn() + 'static) -> Self {
        self.submit = Some(Box::new(callback));
        self
    }
}

impl Component for Form {}
impl LowerToTree for Form {
    fn lower_to_tree(
        &mut self,
        tree: &mut AppTree,
        parent: NodeId,
        registry: &LoweringRegistry,
    ) -> Result<NodeId, ClassParseError> {
        let _origin = self.origin.enter();
        let id = self.content.lower_to_tree(tree, parent, registry)?;
        if self.width.is_some() {
            tree.set_presentation(id, field_geometry(self.width, ""));
        }
        let action = self.submit.take().and_then(|callback| {
            tree.register_node_action(id, move |ctx| {
                callback();
                ctx.mark_dirty();
            })
        });
        tree.set_binding(id, Role::Scope(action));
        Ok(id)
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::{
        components::{Button, Mikui, TextField},
        headless::form::{implicit, submit, Submission},
    };
    use std::{cell::Cell, rc::Rc};

    #[test]
    fn implicit_submit_obeys_tree_order_and_excludes_other_forms_and_disabled_controls() {
        let calls = Rc::new(Cell::new(0));
        let copy = calls.clone();
        let app = Mikui::new()
            .child(TextField::new("outside").required(true))
            .child(
                Form::new(
                    View::new()
                        .child(TextField::new("").disabled(true).required(true))
                        .child(TextField::new("").required(true))
                        .child(Button::new("Submit").submit()),
                )
                .on_submit(move || copy.set(copy.get() + 1)),
            );
        let tree = app.tree();
        let children = &tree.get(tree.root()).unwrap().children;
        let outside = children[0];
        let group = tree.get(children[1]).unwrap().children[0];
        let fields = &tree.get(group).unwrap().children;
        assert_eq!(implicit(tree, outside), None);
        assert_eq!(implicit(tree, fields[1]), Some(fields[2]));
        assert_eq!(
            submit(tree, fields[2], |_, f| !f.required || !f.value.is_empty()),
            Some(Submission::Focus(fields[1]))
        );
        let Some(Submission::Valid(Some(action))) = submit(tree, fields[2], |_, _| true) else {
            panic!()
        };
        tree.actions().fire(action);
        assert_eq!(calls.get(), 1);
    }
}
