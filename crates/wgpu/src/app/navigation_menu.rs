use mikui_core::headless::{NavigationKey, NavigationLink, NavigationOutcome, NavigationTarget};
use mikui_runtime::NodeId;
use std::rc::Rc;
use winit::keyboard::{KeyCode, PhysicalKey};

use super::WgpuApp;
use crate::components::navigation_menu::{
    layout,
    retained::{mount::MountedMenu, ControlRenderer, MenuRenderer},
    valid_bounds,
};
use crate::components::WgpuNavigationMenu;
use mikui_core::error::MikuiError;

impl WgpuApp {
    /// Mount a Navigation Menu beneath an existing retained node. The
    /// callback receives the original target and destination after the menu
    /// has applied its focus and disclosure changes. Removing the returned
    /// node removes all of the menu's retained controls.
    pub fn mount_navigation_menu(
        &mut self,
        parent: NodeId,
        label: &str,
        class: &str,
        menu: WgpuNavigationMenu,
        on_navigate: impl Fn(&mut Self, NavigationTarget, &NavigationLink) + 'static,
    ) -> Result<NodeId, MikuiError> {
        let core = self.core.as_ref().ok_or_else(|| {
            MikuiError::initialization("Navigation Menu requires a retained app tree")
        })?;
        let (model, rtl) = menu.into_model();
        let mounted = MountedMenu::new(
            core.borrow_mut().tree_mut(),
            parent,
            label,
            class,
            model,
            rtl,
            Rc::new(on_navigate),
        )?;
        let id = mounted.id;
        if let Some(registry) = self
            .registry
            .as_mut()
            .filter(|registry| !registry.has_navigation_geometry())
        {
            registry.register(MenuRenderer).register(ControlRenderer);
        }
        self.navigation_menus.push(mounted);
        self.request_redraw();
        Ok(id)
    }

    pub(super) fn navigation_menu_index(&self, node: NodeId) -> Option<usize> {
        let core = self.core.as_ref()?.borrow();
        self.navigation_menu_index_in(core.tree(), node)
    }

    pub(super) fn navigation_menu_index_in(
        &self,
        tree: &mikui_runtime::AppTree,
        node: NodeId,
    ) -> Option<usize> {
        self.navigation_menus.iter().position(|menu| {
            menu.bounds.is_some()
                && menu.is_live(tree)
                && tree
                    .get(node)
                    .is_some_and(|node| node.parent == Some(menu.id))
                && !tree.is_hidden_at_viewport(node, self.scene.viewport.width)
                && menu
                    .target(node)
                    .is_some_and(|target| menu.model.contains(target))
        })
    }

    pub(super) fn activate_navigation_control(&mut self, node: NodeId) -> bool {
        let Some(index) = self.navigation_menu_index(node) else {
            return false;
        };
        let menu = &mut self.navigation_menus[index];
        let target = menu.target(node).expect("live navigation target");
        let outcome = menu.model.press(target);
        self.apply_navigation_outcome(index, outcome)
    }

    fn apply_navigation_outcome(&mut self, index: usize, outcome: NavigationOutcome) -> bool {
        let menu = &self.navigation_menus[index];
        let focus = outcome.focus.and_then(|target| menu.node(target));
        let activation = outcome.activate.and_then(|target| {
            Some((
                Rc::clone(&menu.on_navigate),
                target,
                menu.model.link(target)?.clone(),
            ))
        });
        if outcome.handled {
            if let Some(core) = &self.core {
                menu.sync(core.borrow_mut().tree_mut());
            }
        }
        if let Some(focus) = focus {
            self.set_focused_node(Some(focus));
            self.invalidate_focus_paint();
            self.rebuild_scene_from_tree();
            self.scroll_into_view(focus);
        }
        if let Some((on_navigate, target, link)) = activation {
            on_navigate(self, target, &link);
        }
        outcome.handled
    }

    pub(super) fn apply_navigation_key(&mut self, physical_key: PhysicalKey) -> bool {
        let key = match physical_key {
            PhysicalKey::Code(KeyCode::ArrowLeft) => NavigationKey::Left,
            PhysicalKey::Code(KeyCode::ArrowRight) => NavigationKey::Right,
            PhysicalKey::Code(KeyCode::ArrowUp) => NavigationKey::Up,
            PhysicalKey::Code(KeyCode::ArrowDown) => NavigationKey::Down,
            PhysicalKey::Code(KeyCode::Home) => NavigationKey::Home,
            PhysicalKey::Code(KeyCode::End) => NavigationKey::End,
            _ => return false,
        };
        let Some(node) = self.focused_activation_target() else {
            return false;
        };
        let Some(index) = self.navigation_menu_index(node) else {
            return false;
        };
        let outcome = self.navigation_menus[index].key(node, key);
        self.apply_navigation_outcome(index, outcome)
    }

    pub(super) fn dismiss_drawer_navigation(&mut self) -> bool {
        let (Some(node), Some(core)) = (self.focused_node, &self.core) else {
            return false;
        };
        if !self.sidebar_allows(core.borrow().tree(), node) {
            return false;
        }
        let Some(index) = self.navigation_menu_index(node) else {
            return false;
        };
        let outcome = self.navigation_menus[index].key(node, NavigationKey::Escape);
        if outcome.handled {
            self.cancel_pending_gestures();
        }
        self.apply_navigation_outcome(index, outcome)
    }

    pub(super) fn dismiss_navigation_menus(&mut self) -> bool {
        let Some(core) = &self.core else { return false };
        let mut core = core.borrow_mut();
        let tree = core.tree_mut();
        let mut changed = false;
        let mut restore = None;
        for menu in &mut self.navigation_menus {
            let focus = self.focused_node.and_then(|id| menu.target(id));
            let outcome = menu.model.dismiss(focus);
            if outcome.handled && menu.is_live(tree) {
                menu.sync(tree);
                changed = true;
                restore = restore.or(outcome.focus.and_then(|target| menu.node(target)));
            }
        }
        drop(core);
        if let Some(restore) = restore {
            self.set_focused_node(Some(restore));
            self.rebuild_scene_from_tree();
            self.scroll_into_view(restore);
        }
        changed
    }

    pub(super) fn blur_navigation_menus(&mut self) -> bool {
        let focused = self
            .focused_node
            .is_some_and(|id| self.navigation_menu_index(id).is_some());
        if focused {
            self.set_focused_node(None);
        }
        if self
            .pointer
            .armed()
            .is_some_and(|id| self.navigation_menu_index(id).is_some())
        {
            self.pointer.cancel();
        }
        let closed = self.navigation_focus_changed(None);
        let disarmed = self.update_armed_node();
        focused || closed || disarmed
    }

    pub(super) fn navigation_focus_changed(&mut self, focus: Option<NodeId>) -> bool {
        let Some(core) = &self.core else { return false };
        let mut core = core.borrow_mut();
        let tree = core.tree_mut();
        let mut changed = false;
        for menu in &mut self.navigation_menus {
            if !menu.is_live(tree) {
                continue;
            }
            let old = menu.model.open_group();
            let focus = focus.and_then(|id| menu.target(id));
            menu.model.focus_changed(focus);
            if menu.model.open_group() != old {
                menu.sync(tree);
                changed = true;
            }
        }
        changed
    }

    pub(super) fn update_navigation_hover(&mut self) -> bool {
        if self.pointer.armed().is_some()
            || self.key_pressed_button.is_some()
            || self.menubars.is_open(self.focused_node)
        {
            return false;
        }
        let Some(core) = &self.core else { return false };
        let hovered = self
            .pointer
            .hovered(&self.hit_tests, self.cursor_scale_factor());
        let mut core = core.borrow_mut();
        let tree = core.tree_mut();
        let mut changed = false;
        for menu in &mut self.navigation_menus {
            if menu.bounds.is_none() || !menu.is_live(tree) {
                continue;
            }
            let old = menu.model.open_group();
            menu.hover(hovered, self.focused_node);
            if menu.model.open_group() != old {
                menu.sync(tree);
                changed = true;
            }
        }
        changed
    }

    pub(super) fn reconcile_navigation_layout(&mut self) -> bool {
        if self.navigation_menus.is_empty() {
            return false;
        }
        let Some(core) = &self.core else { return false };
        let mut core = core.borrow_mut();
        let tree = core.tree_mut();
        self.navigation_menus.retain(|menu| menu.is_live(tree));
        let mut changed = false;
        let mut cancel_pointer = false;
        let mut clear_focus = None;
        let menubar_open = self.menubars.is_open(self.focused_node);
        for menu in &mut self.navigation_menus {
            let bounds = self
                .layouts
                .iter()
                .find(|entry| entry.node == menu.id)
                .map(|entry| entry.rect)
                .filter(|&rect| valid_bounds(rect));
            cancel_pointer |= menu.bounds != bounds
                && self
                    .pointer
                    .armed()
                    .is_some_and(|id| menu.target(id).is_some());
            menu.bounds = bounds;
            let old = menu.model.open_group();
            if let Some(bounds) = bounds {
                // Keyboard opening a Menubar need not move either focus or
                // the pointer. Retire a hover preview and its Tab stops.
                if menubar_open {
                    menu.model.pointer_left();
                }
                menu.model
                    .set_layout(layout(bounds, menu.model.items().len()));
            } else {
                menu.model.dismiss(None);
                clear_focus =
                    clear_focus.or(self.focused_node.filter(|&id| menu.target(id).is_some()));
            }
            if menu.model.open_group() != old {
                menu.sync(tree);
                changed = true;
            }
        }
        drop(core);
        if cancel_pointer {
            self.pointer.cancel();
            changed |= self.update_armed_node();
        }
        let stale_focus = self.focused_node.is_some_and(|id| {
            self.core
                .as_ref()
                .is_some_and(|core| core.borrow().tree().get(id).is_none())
        });
        if clear_focus.is_some() || stale_focus {
            self.set_focused_node(None);
            changed = true;
        }
        changed
    }
}

#[cfg(test)]
mod tests;
