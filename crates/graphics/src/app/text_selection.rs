//! Finding the selectable text under the pointer of a window.

use mikui_core::text_selection::TextPosition;
use mikui_runtime::NodeId;

use super::WgpuApp;
use crate::types::Point;

#[allow(dead_code, reason = "no pointer input uses it yet")]
impl WgpuApp {
    /// The topmost selectable text under `point`, in scene coordinates, and
    /// the offset in its source. `None` where something is over the text, or
    /// where an open overlay keeps the pointer from it.
    pub(crate) fn text_at(&self, point: Point) -> Option<(NodeId, usize)> {
        if !self.overlay_allows_point(point) {
            return None;
        }
        let core = self.core.as_ref()?.borrow();
        let tree = core.tree();
        self.text_selection
            .text_at(tree, self.text_system.as_ref(), &self.hit_tests, point)
            .filter(|&(node, _)| self.overlay_allows(tree, node))
    }

    /// The position in `container` nearest to `point`, for a drag.
    pub(crate) fn text_position_in(&self, container: NodeId, point: Point) -> Option<TextPosition> {
        let core = self.core.as_ref()?.borrow();
        let bounds = self
            .layouts
            .iter()
            .find(|layout| layout.node == container)
            .map(|layout| layout.rect);
        self.text_selection.position_in(
            core.tree(),
            self.text_system.as_ref(),
            container,
            bounds,
            point,
        )
    }
}

#[cfg(test)]
mod tests {
    use mikui_core::components::{Dialog, Mikui, Popover, Text, View};
    use mikui_core::text_selection::TextPosition;
    use mikui_runtime::NodeKind;

    use super::*;
    use crate::{Primitive, WgpuRendererRegistry};

    fn highlights(app: &WgpuApp) -> usize {
        let fill = app.theme.tokens.input_selection_fill;
        app.scene
            .primitives
            .iter()
            .filter(|p| matches!(p, Primitive::Quad(quad) if quad.fill == fill))
            .count()
    }

    #[test]
    fn a_rebuild_paints_the_selection_and_finds_the_text_under_a_point() {
        let core = Mikui::new().child(
            View::new()
                .class("flex flex-col")
                .selectable(true)
                .child(Text::new("first"))
                .child(Text::new("second")),
        );
        let mut app = WgpuApp::with_app_tree(core, WgpuRendererRegistry::with_defaults());
        app.rebuild_scene_from_tree();
        let (container, texts) = {
            let core = app.core.as_ref().unwrap().borrow();
            let tree = core.tree();
            let container = tree.get(tree.root()).unwrap().children[0];
            (container, tree.get(container).unwrap().children.clone())
        };
        let rect = |app: &WgpuApp, node| app.layouts.iter().find(|l| l.node == node).unwrap().rect;
        let second = rect(&app, texts[1]);
        let point = Point::new(second.origin.x + 1.0, second.origin.y + 2.0);
        assert_eq!(app.text_at(point), Some((texts[1], 0)));
        assert_eq!(
            app.text_position_in(container, Point::new(0.0, second.height_end() + 500.0)),
            Some(TextPosition::Node {
                node: texts[1],
                offset: 6
            })
        );

        assert_eq!(highlights(&app), 0);
        {
            let owner = app.core.as_ref().unwrap().clone();
            let mut core = owner.borrow_mut();
            assert!(app.interaction.select_all(core.tree_mut(), container));
        }
        app.rebuild_scene_from_tree();
        assert_eq!(highlights(&app), 2);
        assert!(app.interaction.viewport_width.is_some());

        // A changed source ends the selection in the frame that shows it.
        {
            let owner = app.core.as_ref().unwrap().clone();
            let mut core = owner.borrow_mut();
            assert!(matches!(
                core.tree().get(texts[0]).unwrap().kind,
                NodeKind::Text(_)
            ));
            assert!(core.tree_mut().set_text(texts[0], "changed"));
        }
        app.rebuild_scene_from_tree();
        assert_eq!(highlights(&app), 0);
        assert!(app.interaction.text_selection.is_none());
    }

    fn node(app: &WgpuApp, content: &str) -> NodeId {
        let core = app.core.as_ref().unwrap().borrow();
        let id = core
            .tree()
            .nodes()
            .find(|node| matches!(&node.kind, NodeKind::Text(text) if text.content == content))
            .unwrap_or_else(|| panic!("no text {content:?}"))
            .id;
        id
    }

    fn start_of(app: &WgpuApp, node: NodeId) -> Point {
        let rect = app.layouts.iter().find(|l| l.node == node).unwrap().rect;
        Point::new(rect.origin.x + 1.0, rect.origin.y + rect.size.height / 2.0)
    }

    fn click(app: &mut WgpuApp, label: &str) {
        let at = start_of(app, node_or_button(app, label));
        app.handle_mouse_press(at, std::time::Instant::now());
        app.handle_mouse_release(at);
        app.rebuild_scene_from_tree();
    }

    fn node_or_button(app: &WgpuApp, label: &str) -> NodeId {
        let core = app.core.as_ref().unwrap().borrow();
        let id = core
            .tree()
            .nodes()
            .find(|node| match &node.kind {
                NodeKind::Button(button) => button.label == label,
                // The trigger of a dialog.
                NodeKind::Custom { props, .. } => props["label"] == label,
                _ => false,
            })
            .unwrap_or_else(|| panic!("no button {label:?}"))
            .id;
        id
    }

    /// A text under an open panel, or behind the backdrop of a dialog, is not
    /// found; a text in the panel is.
    #[test]
    fn an_open_overlay_keeps_the_pointer_from_the_text_under_it() {
        let inside = || View::new().selectable(true).child(Text::new("inside"));
        for (name, core) in [
            (
                "popover",
                Mikui::new().child(
                    View::new()
                        .class("flex flex-col")
                        .selectable(true)
                        .child(Popover::new("Open", "Title").child(inside()))
                        .child(Text::new("under"))
                        .child(View::new().class("flex flex-col h-96")),
                ),
            ),
            (
                "dialog",
                Mikui::new().child(
                    View::new()
                        .class("flex flex-col")
                        .selectable(true)
                        .child(Text::new("under"))
                        .child(Dialog::new("Open", "Title").child(inside())),
                ),
            ),
        ] {
            let mut app = WgpuApp::with_app_tree(core, WgpuRendererRegistry::with_defaults());
            app.rebuild_scene_from_tree();
            let under = node(&app, "under");
            // Well inside the line: a panel's rounded corner leaves the very
            // start of a line under it uncovered.
            let mut point = start_of(&app, under);
            point.x += 20.0;
            let found = |app: &WgpuApp, point| app.text_at(point).map(|(node, _)| node);
            assert_eq!(found(&app, point), Some(under), "{name}");
            click(&mut app, "Open");
            let inside = node(&app, "inside");
            assert_eq!(
                app.text_at(start_of(&app, inside)),
                Some((inside, 0)),
                "{name}"
            );
            assert_eq!(found(&app, point), None, "{name}");
        }
    }
}
