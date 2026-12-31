//! Tabs as ordinary elements: a wrapper holds a list, with one trigger for each
//! tab, and after the list one panel for each tab that has content.

mod parts;

use std::rc::Rc;

use mikui_runtime::{AppTree, ClassParseError, NodeId};
use mikui_vector::Document;

use super::{ButtonIconPosition, Component, LowerToTree, LoweringRegistry};
pub use mikui_style::measured::shadcn_nova::tabs::{Orientation, Variant};
pub use parts::{
    element, part, read, root_of, select, select_first, select_last, select_next, select_previous,
    TabsElement, TabsPart, TabsReading,
};

/// One tab of [`Tabs`]: its trigger, and what its panel shows.
pub struct TabItem {
    label: String,
    content: Option<Box<dyn Component>>,
    disabled: bool,
    icon: Option<(Option<ButtonIconPosition>, Document)>,
}

impl TabItem {
    pub fn new(label: impl Into<String>) -> Self {
        Self {
            label: label.into(),
            content: None,
            disabled: false,
            icon: None,
        }
    }

    /// What the panel shows while the tab is selected. A tab without content
    /// has no panel.
    pub fn content(mut self, content: impl Component + 'static) -> Self {
        self.content = Some(Box::new(content));
        self
    }

    /// The tab cannot be selected. It can still be reached with the arrows.
    pub fn disabled(mut self, disabled: bool) -> Self {
        self.disabled = disabled;
        self
    }

    /// A decorative icon before the label, with the trigger's usual padding.
    pub fn icon(mut self, document: Document) -> Self {
        self.icon = Some((None, document));
        self
    }

    /// A decorative icon at one end of the trigger, with less padding there.
    pub fn icon_at(mut self, position: ButtonIconPosition, document: Document) -> Self {
        self.icon = Some((Some(position), document));
        self
    }
}

/// A set of panels of which one is shown, chosen by a row or column of tabs.
///
/// The selected tab and the tab stop are separate: the arrows, Home and End
/// move the focus, and Enter, Space or a click select. See
/// [`activate_on_focus`](Self::activate_on_focus).
///
/// When a view runs again, the chosen tab is found by the key of its content,
/// or by its label. What is inside a panel, such as typed text, moves with its
/// tab only when the content has a key, from
/// [`Cx::component`](crate::application::Cx::component).
pub struct Tabs {
    tabs: Vec<TabItem>,
    value: Option<usize>,
    /// `value` is the application's.
    decided: bool,
    disabled: bool,
    activate_on_focus: bool,
    variant: Variant,
    orientation: Orientation,
    class: String,
    retired: mikui_runtime::tree::Retired,
    on_change: Option<Rc<dyn Fn(usize)>>,
    origin: crate::origin::Origin,
}

impl Tabs {
    #[cfg_attr(debug_assertions, track_caller)]
    pub fn new() -> Self {
        Self {
            origin: crate::origin::Origin::caller(),
            tabs: Vec::new(),
            value: None,
            decided: false,
            disabled: false,
            activate_on_focus: false,
            variant: Variant::Default,
            orientation: Orientation::Horizontal,
            class: String::new(),
            retired: Default::default(),
            on_change: None,
        }
    }

    /// Append a tab: its trigger label, and the content its panel shows
    /// while selected. Pass a [`super::View`] built up with multiple
    /// `.child(...)` calls for a panel that needs more than one element.
    pub fn tab(self, label: impl Into<String>, content: impl Component + 'static) -> Self {
        self.item(TabItem::new(label).content(content))
    }

    pub fn item(mut self, item: TabItem) -> Self {
        self.tabs.push(item);
        self
    }

    /// The tab selected at the start, else the first enabled one. The
    /// component owns the selection afterwards. An index out of range is the
    /// last tab.
    pub fn default_selected(mut self, index: usize) -> Self {
        self.value = Some(index);
        self
    }

    /// The selected tab, decided by the application. A choice reports the
    /// wanted index to [`on_change`](Self::on_change) and selects nothing. An
    /// index out of range is clamped as in
    /// [`default_selected`](Self::default_selected).
    pub fn selected(mut self, index: usize) -> Self {
        self.value = Some(index);
        self.decided = true;
        self
    }

    pub fn disabled(mut self, disabled: bool) -> Self {
        self.disabled = disabled;
        self
    }

    /// Select a tab as soon as it gets the focus. Off by default.
    pub fn activate_on_focus(mut self, activate_on_focus: bool) -> Self {
        self.activate_on_focus = activate_on_focus;
        self
    }

    pub fn variant(mut self, variant: Variant) -> Self {
        self.variant = variant;
        self
    }

    pub fn orientation(mut self, orientation: Orientation) -> Self {
        self.orientation = orientation;
        self
    }

    /// Classes of the wrapper.
    pub fn class(mut self, class: impl Into<String>) -> Self {
        self.class = class.into();
        self
    }

    /// Fires with the newly selected index when the selection changes, or with
    /// the wanted one when the application decides
    /// [`selected`](Self::selected). A host calls it after input; the
    /// [`select`] functions return the action to fire.
    pub fn on_change<F>(mut self, handler: F) -> Self
    where
        F: Fn(usize) + 'static,
    {
        self.on_change = Some(Rc::new(handler));
        self
    }
}

impl Default for Tabs {
    #[cfg_attr(debug_assertions, track_caller)]
    fn default() -> Self {
        Self::new()
    }
}

impl Component for Tabs {}

impl LowerToTree for Tabs {
    fn lower_to_tree(
        &mut self,
        tree: &mut AppTree,
        parent: NodeId,
        registry: &LoweringRegistry,
    ) -> Result<NodeId, ClassParseError> {
        let _origin = self.origin.enter();
        let config = parts::Config {
            labels: self.tabs.iter().map(|tab| tab.label.clone()).collect(),
            disabled_tabs: self.tabs.iter().map(|tab| tab.disabled).collect(),
            disabled: self.disabled,
            value: self.value,
            decided: self.decided,
            activate_on_focus: self.activate_on_focus,
            variant: self.variant,
            orientation: self.orientation,
        };
        let class = std::mem::take(&mut self.class);
        let tree = &mut *self.retired.scope(tree);
        let on_change = super::take_handler(tree, &mut self.on_change);
        parts::mount(
            tree,
            parent,
            registry,
            config,
            &class,
            &mut self.tabs,
            on_change,
        )
    }
}

#[cfg(test)]
mod tests;
