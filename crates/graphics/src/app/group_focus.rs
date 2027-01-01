//! The focus of a group of views marked with [`TabindexFocus`]: its members
//! take it as elements with a tabindex do in a browser.

use mikui_core::components::view_input::{TabindexFocus, ViewEvent};
use mikui_runtime::{view_geometry::ElementAttributes, AppTree, NodeId};

use super::WgpuApp;
use crate::types::Point;

/// The root of the marked group `id` is a member of, disabled or not.
fn group_of(tree: &AppTree, id: NodeId) -> Option<NodeId> {
    crate::walker::view_input_owner(tree, id).filter(|&root| {
        tree.presentation::<TabindexFocus>(root).is_some() && !tree.inherits_disabled(id)
    })
}

/// Whether a member is in the Tab order: by its `tabindex`, or because it
/// holds the focus, so that Tab leaves from its place. `None` for one without
/// either, and for any other node.
pub(super) fn tab_stop(tree: &AppTree, id: NodeId, focused: Option<NodeId>) -> Option<bool> {
    group_of(tree, id)?;
    if focused == Some(id) {
        return Some(true);
    }
    let attributes = tree.presentation::<ElementAttributes>(id)?;
    let (_, value) = attributes.0.iter().find(|(name, _)| *name == "tabindex")?;
    Some(value.parse::<i32>().ok()? >= 0)
}

impl WgpuApp {
    /// The group of a member that input can reach, a disabled member too.
    pub(super) fn member_owner(&self, tree: &AppTree, id: NodeId) -> Option<NodeId> {
        (self.overlay_allows(tree, id)
            && !tree.is_hidden_at_viewport(id, self.scene.viewport.width))
        .then(|| group_of(tree, id))
        .flatten()
    }

    /// The member under `cursor`, a disabled one too.
    pub(super) fn member_at(&self, cursor: Point) -> Option<NodeId> {
        if !self.overlay_allows_point(cursor)
            || !self.mouse_input_allowed_given_open_alert_dialog(cursor)
        {
            return None;
        }
        let id = crate::pointer::hit_entry(&self.hit_tests, cursor)?.node;
        let core = self.core.as_ref()?.borrow();
        self.member_owner(core.tree(), id).map(|_| id)
    }

    /// A press that nothing takes. See [`crate::tab_place`].
    pub(super) fn press_blank(&mut self, cursor: Point) -> bool {
        if self.has_open_alert_dialog() || self.popovers.top().is_some() {
            return false;
        }
        let Some(core) = self.core.as_ref() else {
            return false;
        };
        let drops = {
            let core = core.borrow();
            if !crate::tab_place::blank(core.tree(), &self.hit_tests, cursor) {
                return false;
            }
            self.tab_place = crate::tab_place::under(core.tree(), &self.layouts, cursor);
            let focused = self.interaction.focused_node;
            focused.is_some_and(|id| crate::tab_place::drops(core.tree(), id))
        };
        drops && self.sync_focused_node_on_click(None)
    }

    /// A press on a member: it takes the focus, or drops it when disabled.
    pub(super) fn press_member(&mut self, member: NodeId) {
        let target = self.core.as_ref().and_then(|core| {
            (!crate::walker::view_disabled(core.borrow().tree(), member)).then_some(member)
        });
        self.handle_text_field_focus_click(target);
        self.sync_focused_node_on_click(target);
        if let Some(target) = target {
            self.focus_member(target);
        } else if let Some(core) = self.core.as_ref() {
            self.tab_place = crate::tab_place::group(core.borrow().tree(), member);
        }
    }

    /// As [`Self::press_member`], for a press that chooses nothing.
    pub(super) fn secondary_press_member(&mut self, member: NodeId) {
        let enabled = self.core.as_ref().is_some_and(|core| {
            let core = core.borrow();
            !crate::walker::view_disabled(core.tree(), member)
        });
        if enabled {
            self.dispatch_view_input(member, ViewEvent::SecondaryPress(member));
        }
        self.press_member(member);
    }

    /// The user moved the focus to `member`: its view hears it, if it is one
    /// of a marked group.
    pub(super) fn focus_member(&mut self, member: NodeId) -> bool {
        let grouped = self
            .core
            .as_ref()
            .is_some_and(|core| group_of(core.borrow().tree(), member).is_some());
        grouped && self.dispatch_view_input(member, ViewEvent::Focus(member))
    }
}
