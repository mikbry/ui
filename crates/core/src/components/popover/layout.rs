//! Compose popover triggers and forms from ordinary views and controls.
use super::PopoverContent;
use crate::components::{Field, View};
use mikui_style::popover_layout as style;

/// A horizontal group of related triggers that wraps in the inherited direction.
#[cfg_attr(debug_assertions, track_caller)]
pub fn trigger_row() -> View {
    View::new().class(style::TRIGGER_ROW)
}

#[cfg_attr(debug_assertions, track_caller)]
pub fn spaced_triggers() -> View {
    View::new().class(style::SPACED_TRIGGERS)
}

#[cfg_attr(debug_assertions, track_caller)]
pub fn trigger_stack() -> View {
    View::new().class(style::TRIGGER_STACK)
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum FormWidth {
    Narrow,
    Wide,
}

impl PopoverContent {
    /// Size a short message independently of the default panel width.
    pub fn short_message(self, text: impl Into<String>) -> Self {
        self.width(style::SHORT_MESSAGE_WIDTH).text(text)
    }

    /// Align labels across a collection of editable fields. Fields retain their
    /// IDs, editor state and accessibility relationships.
    pub fn fields(self, width: FormWidth, fields: impl IntoIterator<Item = Field>) -> Self {
        let recipe = match width {
            FormWidth::Narrow => style::NARROW,
            FormWidth::Wide => style::WIDE,
        };
        let group = fields
            .into_iter()
            .fold(View::new().class(recipe.group), |group, field| {
                group.child(field.inline_columns(recipe.row, recipe.label, recipe.editor))
            });
        self.width(recipe.width).child(group)
    }
}
