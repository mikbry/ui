use std::{cell::Cell, rc::Rc};

use mikui_core::components::{LowerToTree, Mikui, Text};
use mikui_runtime::{ClassParseError, NodeId};
use mikui_wgpu::WgpuApp;
use showcase_common::item::{items, READY};

pub struct Preview {
    status: NodeId,
    pending: Rc<Cell<Option<String>>>,
}

impl Preview {
    pub fn mount(core: &mut Mikui, parent: NodeId) -> Result<Self, ClassParseError> {
        let registry = core.registry().clone();
        let tree = core.tree_mut();
        let pending = Rc::new(Cell::new(None));
        let next = pending.clone();
        items(move |message| next.set(Some(message))).lower_to_tree(tree, parent, &registry)?;
        let status = Text::new(READY).lower_to_tree(tree, parent, &registry)?;
        Ok(Self { status, pending })
    }

    // Wait until the dispatch borrow ends. Keep the focused button mounted.
    pub fn sync(&self, app: &mut WgpuApp) {
        if let Some(message) = self.pending.take() {
            app.core()
                .unwrap()
                .borrow_mut()
                .tree_mut()
                .set_text(self.status, &message);
            app.request_redraw();
        }
    }
}

#[cfg(test)]
mod tests {
    use crate::catalogue::{find, Catalogue};
    use mikui_runtime::{access_semantics, NodeKind};
    use mikui_wgpu::{
        pointer::{hit_test, KeyboardActivation},
        Point,
    };
    use std::rc::Rc;

    #[test]
    fn narrow_actions_stay_inside_preview_and_keep_focus_until_unmount() {
        let (core, mut catalogue) = Catalogue::build(|_| {}).unwrap();
        let mut app = crate::desktop::renderer(core).unwrap();
        let core = Rc::clone(app.core().unwrap());
        catalogue.select(&mut app, find("item").unwrap()).unwrap();
        app.set_surface_size(480, 840, 1.);
        assert!(app.update_frame());
        let button = |label: &str| {
            core.borrow()
                .tree()
                .nodes()
                .find(|node| {
                    matches!(
                        &node.kind, NodeKind::Button(b) if b.label == label
                    )
                })
                .unwrap()
                .id
        };
        let (open, share, refresh) = (button("Open"), button("Share"), button("Refresh"));
        assert!(!app.focus_node(share));
        assert!(app.apply_tab_press(true));
        assert_eq!(app.focused_node(), Some(refresh));
        assert!(app.apply_tab_press(true));
        assert_eq!(app.focused_node(), Some(open));
        app.update_frame();

        let status = |expected: &str| {
            core.borrow().tree().nodes().any(|node| {
                matches!(
                    &node.kind, NodeKind::Text(t) if t.content == expected
                )
            })
        };
        let hit = |app: &mikui_wgpu::WgpuApp, id| {
            let hits = app.hit_test_entries();
            let rect = hits.iter().find(|h| h.node == id).unwrap().rect;
            assert!(
                rect.origin.x >= 224. && rect.origin.x + rect.size.width <= 480.,
                "{rect:?}"
            );
            let entry = hit_test(
                hits,
                Point::new(
                    rect.origin.x + rect.size.width / 2.,
                    rect.origin.y + rect.size.height / 2.,
                ),
            )?;
            assert_eq!(entry.node, id);
            entry.action
        };
        let open_action = hit(&app, open).unwrap();
        assert!(hit(&app, share).is_none());
        core.borrow_mut().tree_mut().fire_action(open_action);
        catalogue.sync(&mut app).unwrap();
        app.update_frame();
        assert!(status("Open (1)"));
        assert_eq!(app.focused_node(), Some(open));
        assert!(app.apply_tab_press(false));
        assert_eq!(app.focused_node(), Some(refresh));
        let width = app.scene().viewport.width;
        for (key, expected) in [("Enter", "Refresh (2)"), (" ", "Refresh (3)")] {
            let action = {
                let mut owner = core.borrow_mut();
                let tree = owner.tree_mut();
                assert!(!access_semantics(tree.get(share).unwrap()).focusable);
                KeyboardActivation::new(tree, refresh, width, key)
                    .unwrap()
                    .release(tree, refresh, app.focused_node(), width, key)
                    .unwrap()
                    .unwrap()
            };
            assert_eq!(hit(&app, refresh), Some(action));
            core.borrow_mut().tree_mut().fire_action(action);
            catalogue.sync(&mut app).unwrap();
            app.update_frame();
            assert!(status(expected));
            assert_eq!(app.focused_node(), Some(refresh));
        }
        catalogue.select(&mut app, find("badge").unwrap()).unwrap();
        assert!(core.borrow().tree().get(refresh).is_none());
        assert!(!core.borrow().tree().actions().contains(open_action));
    }
}
