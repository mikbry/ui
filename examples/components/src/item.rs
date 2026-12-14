use std::{cell::Cell, rc::Rc};

use mikui_core::components::{LowerToTree, Mikui, Text};
use mikui_runtime::{ClassParseError, NodeId};
use mikui_wgpu::{Size, WgpuApp};
use showcase_common::item::{items, READY};

pub struct Preview {
    status: NodeId,
    viewport: Option<Size>,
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
        Ok(Self {
            status,
            pending,
            viewport: None,
        })
    }

    // Wait until the dispatch borrow ends. Keep the focused button mounted.
    pub fn sync(&mut self, app: &mut WgpuApp) {
        // Reflow can move the focused action outside its scroll area.
        // Reveal it once per resize, leaving wheel scrolling independent.
        let viewport = app.scene().viewport;
        if self.viewport.replace(viewport) != Some(viewport)
            && app.focused_node().is_some_and(|id| app.focus_node(id))
        {
            app.rebuild_scene_from_tree();
            app.request_redraw();
        }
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
        WgpuApp,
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
        let hit = |app: &WgpuApp, id| {
            let hits = app.hit_test_entries();
            let entry = hits.iter().find(|h| h.node == id).expect("visible button");
            let rect = entry.rect;
            let clip = entry.clip_rect.unwrap();
            let viewport = app.scene().viewport;
            assert!(
                rect.origin.x >= clip.origin.x.max(0.)
                    && rect.origin.y >= clip.origin.y.max(0.)
                    && rect.width_end() <= viewport.width.min(clip.width_end())
                    && rect.height_end() <= viewport.height.min(clip.height_end()),
                "{rect:?} outside {clip:?} or {viewport:?}"
            );
            let entry = hit_test(hits, rect.center())?;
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
        app.update_frame();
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
        let refresh_action = hit(&app, refresh).unwrap();
        for width in [900, 768, 640, 480, 360, 320, 280, 260] {
            app.set_surface_size(width, 240, 1.);
            assert!(app.update_frame());
            catalogue.sync(&mut app).unwrap();
            assert_eq!(hit(&app, refresh), Some(refresh_action));
            if width >= 768 {
                assert!(app
                    .hit_test_entries()
                    .iter()
                    .any(|entry| entry.node == refresh && entry.rect.origin.x >= 224.));
            }
            for (reverse, id, action) in
                [(true, open, open_action), (false, refresh, refresh_action)]
            {
                assert!(app.apply_tab_press(reverse));
                app.update_frame();
                assert_eq!(app.focused_node(), Some(id));
                assert_eq!(hit(&app, id), Some(action));
            }
        }
        // Leaving the stacked Item layout must restore the fixed sidebar
        // and leave all four keycaps visible beside it.
        app.set_surface_size(360, 240, 1.);
        catalogue.select(&mut app, find("kbd").unwrap()).unwrap();
        assert!(app.update_frame());
        assert_eq!(app.focused_node(), None);
        let legends: Vec<_> = app
            .scene()
            .primitives
            .iter()
            .filter_map(|primitive| match primitive {
                mikui_wgpu::Primitive::Text(text)
                    if ["⌘", "⇧", "⌥", "⌃"].contains(&text.content.as_str()) =>
                {
                    assert!(text.rect.origin.x >= 224. && text.rect.width_end() <= 360.);
                    Some(text.content.as_str())
                }
                _ => None,
            })
            .collect();
        assert_eq!(legends, ["⌘", "⇧", "⌥", "⌃"]);
        assert!(core.borrow().tree().get(refresh).is_none());
        assert!(!core.borrow().tree().actions().contains(open_action));
        assert!(!core.borrow().tree().actions().contains(refresh_action));
        catalogue.select(&mut app, find("item").unwrap()).unwrap();
        assert!(app.update_frame());
        assert_ne!(button("Refresh"), refresh);
        core.borrow_mut().tree_mut().fire_action(refresh_action);
        catalogue.sync(&mut app).unwrap();
        assert!(status(super::READY));
    }
}
