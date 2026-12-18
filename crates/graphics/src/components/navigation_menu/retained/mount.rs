use std::rc::Rc;
use std::sync::Weak;

use mikui_core::headless::{
    NavigationItem, NavigationKey, NavigationLink, NavigationMenu, NavigationOutcome,
    NavigationTarget,
};
use mikui_runtime::{AppTree, NodeId};

use crate::{Rect, WgpuApp};
use mikui_core::error::MikuiError;

use super::{control_props, props, CONTROL, MENU};

type OnNavigate = Rc<dyn Fn(&mut WgpuApp, NavigationTarget, &NavigationLink)>;

pub(crate) struct MountedMenu {
    pub id: NodeId,
    tree: Weak<()>,
    pub model: NavigationMenu,
    pub rtl: bool,
    controls: Vec<(NavigationTarget, NodeId)>,
    pub bounds: Option<Rect>,
    pub on_navigate: OnNavigate,
}

impl MountedMenu {
    pub fn new(
        tree: &mut AppTree,
        parent: NodeId,
        label: &str,
        class: &str,
        mut model: NavigationMenu,
        rtl: bool,
        on_navigate: OnNavigate,
    ) -> Result<Self, MikuiError> {
        if tree.get(parent).is_none() {
            return Err(MikuiError::initialization(
                "Navigation Menu parent is missing",
            ));
        }
        model.dismiss(None);
        let items = model.items();
        let rows = items.len()
            + items
                .iter()
                .map(|item| match item {
                    NavigationItem::Group { links, .. } => links.len(),
                    NavigationItem::Link(_) => 0,
                })
                .max()
                .unwrap_or_default();
        let id = tree
            .push_custom(
                parent,
                MENU,
                serde_json::json!({
                    "items": items.len(),
                    "rows": rows.max(2),
                    "rtl": rtl,
                    "a11y": { "role": "navigation", "name": label },
                }),
                class,
            )
            .map_err(|error| MikuiError::initialization(error.to_string()))?;

        let mut controls = Vec::new();
        for (item, entry) in items.iter().enumerate() {
            let item_target = NavigationTarget::Item(item);
            let links = match entry {
                NavigationItem::Group { links, .. } => links.len(),
                NavigationItem::Link(_) => 0,
            };
            for target in std::iter::once(item_target)
                .chain((0..links).map(|index| NavigationTarget::Link { group: item, index }))
            {
                let class = if matches!(target, NavigationTarget::Link { .. }) {
                    "hidden"
                } else {
                    ""
                };
                let node = tree
                    .push_custom(id, CONTROL, control_props(&model, target), class)
                    .expect("static navigation control class");
                controls.push((target, node));
            }
        }
        Ok(Self {
            id,
            tree: tree.identity(),
            model,
            rtl,
            controls,
            bounds: None,
            on_navigate,
        })
    }

    pub fn is_live(&self, tree: &AppTree) -> bool {
        self.tree.ptr_eq(&tree.identity())
            && tree
                .get(self.id)
                .is_some_and(|node| props(node, MENU).is_some())
    }

    pub fn target(&self, id: NodeId) -> Option<NavigationTarget> {
        self.controls
            .iter()
            .find(|(_, node)| *node == id)
            .map(|(target, _)| *target)
    }

    pub fn node(&self, target: NavigationTarget) -> Option<NodeId> {
        self.controls
            .iter()
            .find(|(candidate, _)| *candidate == target)
            .map(|(_, node)| *node)
    }

    pub fn sync(&self, tree: &mut AppTree) {
        for &(target, id) in &self.controls {
            tree.set_custom_props(id, &control_props(&self.model, target));
            if matches!(target, NavigationTarget::Link { .. }) {
                let class = if self.model.contains(target) {
                    ""
                } else {
                    "hidden"
                };
                tree.set_class(id, class)
                    .expect("static navigation control class");
            }
        }
    }

    pub fn key(&mut self, node: NodeId, key: NavigationKey) -> NavigationOutcome {
        self.target(node)
            .map(|target| self.model.key(target, key, self.rtl))
            .unwrap_or_default()
    }

    pub fn hover(&mut self, hovered: Option<NodeId>, focused: Option<NodeId>) {
        match hovered.and_then(|id| self.target(id)) {
            Some(NavigationTarget::Item(item)) => self
                .model
                .hover(item, focused.and_then(|id| self.target(id))),
            Some(NavigationTarget::Link { .. }) => {}
            None => self.model.pointer_left(),
        }
    }
}
