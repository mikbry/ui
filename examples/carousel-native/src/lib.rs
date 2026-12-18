//! Host input/focus recipe, deliberately outside the renderer and shared tree.
use std::{
    cell::RefCell,
    rc::{Rc, Weak},
};

use mikui_core::{
    error::MikuiError,
    headless::{Carousel, CarouselOrientation, Focusable},
};
use mikui_graphics::{
    components::{button, carousel, label, CarouselControl},
    rect_contains, ButtonSize, ButtonState, ButtonVariant, Point, Rect, Scene, Size, TextVariant,
    WgpuApp, WgpuRenderCtx, WgpuRenderOutcome, WgpuRenderable, WgpuRendererRegistry, WgpuTheme,
};
use mikui_runtime::{AppTree, Node, NodeId, NodeKind};

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Target {
    Before,
    Control(usize, CarouselControl),
    Slide(usize, usize),
    Disable,
    Empty,
    Last,
    After,
}

struct Mount {
    node: NodeId,
    core: Weak<RefCell<mikui_core::components::Mikui>>,
    viewport: Size,
}

pub struct Recipe {
    mount: Option<Mount>,
    pub models: [Carousel; 2],
    pub focus: Option<Target>,
    pub host_actions: usize,
    pub slide_actions: usize,
    hits: Vec<(Target, Rect)>,
    pressed: Option<Target>,
    armed_key: Option<(String, Target)>,
}

impl Default for Recipe {
    fn default() -> Self {
        Self {
            mount: None,
            models: [
                Carousel::builder().slide_count(3).build(),
                Carousel::builder()
                    .slide_count(3)
                    .orientation(CarouselOrientation::Vertical)
                    .looping(true)
                    .build(),
            ],
            focus: None,
            host_actions: 0,
            slide_actions: 0,
            hits: Vec::new(),
            pressed: None,
            armed_key: None,
        }
    }
}

impl Recipe {
    // Paint is never called for hidden/removed nodes. Check the associated
    // generational ID and its ancestors independently of paint before input.
    fn mounted(&self) -> bool {
        let Some(mount) = &self.mount else {
            return false;
        };
        let Some(core) = mount.core.upgrade() else {
            return false;
        };
        let core = core.borrow();
        let tree = core.tree();
        tree.get(mount.node).is_some_and(|node| {
            matches!(&node.kind, NodeKind::Custom { type_name, .. } if type_name == "carousel-native-recipe")
        }) && !tree.is_hidden_at_viewport(mount.node, mount.viewport.width)
            && mount.viewport.width >= 700.0
            && mount.viewport.height >= 700.0
    }

    fn reconcile_mount(&mut self) -> bool {
        if !self.mounted() {
            self.hits.clear();
            self.cancel();
            return false;
        }
        !self.hits.is_empty()
    }

    /// Reconcile against the current logical viewport before routing a host
    /// event and after rebuilding. Teardown clears hits, focus and both presses;
    /// showing the same node again requires fresh regions from the renderer.
    pub fn sync_mount(&mut self, app: &WgpuApp) {
        if let Some(mount) = &mut self.mount {
            mount.viewport = app.scene().viewport;
        }
        self.reconcile_mount();
    }

    pub fn set_focus(&mut self, target: Option<Target>) {
        if !self.reconcile_mount() {
            return;
        }
        self.update_focus(target);
    }

    fn update_focus(&mut self, target: Option<Target>) {
        self.armed_key = None;
        self.focus = target;
        for (i, model) in self.models.iter_mut().enumerate() {
            model.blur();
            if target == Some(Target::Control(i, CarouselControl::Navigation)) {
                model.focus();
            }
        }
    }

    pub fn focus_order(&self) -> Vec<Target> {
        if !self.mounted() || self.hits.is_empty() {
            return Vec::new();
        }
        let mut order = vec![Target::Before];
        for (i, model) in self.models.iter().enumerate() {
            order.extend([
                Target::Control(i, CarouselControl::Navigation),
                Target::Control(i, CarouselControl::Previous),
            ]);
            if let Some(selected) = model.selected() {
                order.push(Target::Slide(i, selected));
            }
            order.push(Target::Control(i, CarouselControl::Next));
        }
        order.extend([Target::Disable, Target::Empty, Target::Last, Target::After]);
        order
    }

    fn recover_focus(&mut self) {
        if let Some(Target::Slide(i, selected)) = self.focus {
            if self.models[i].selected() != Some(selected) {
                self.update_focus(Some(Target::Control(i, CarouselControl::Navigation)));
            }
        }
    }

    pub fn activate(&mut self, target: Target) {
        if !self.reconcile_mount() {
            return;
        }
        match target {
            Target::Control(i, CarouselControl::Previous) => self.models[i].previous(),
            Target::Control(i, CarouselControl::Next) => self.models[i].next(),
            Target::Control(_, CarouselControl::Navigation) => {}
            Target::Slide(i, selected) if self.models[i].selected() == Some(selected) => {
                self.slide_actions += 1
            }
            Target::Slide(_, _) => {}
            Target::Before | Target::After => self.host_actions += 1,
            Target::Disable => {
                let disabled = !self.models[0].is_disabled();
                for model in &mut self.models {
                    model.set_disabled(disabled);
                }
            }
            Target::Empty => {
                let count = if self.models[0].slide_count() == 0 {
                    3
                } else {
                    0
                };
                for model in &mut self.models {
                    model.set_slide_count(count);
                }
            }
            Target::Last => self.models[0].select(usize::MAX),
        }
        self.recover_focus();
    }

    /// Called only on key presses. Modified keys bypass the recipe except
    /// Shift+Tab. Enter/Space activate on matching release, never on repeat.
    pub fn key_down(&mut self, key: &str, shift: bool, modified: bool, repeat: bool) -> bool {
        if !self.reconcile_mount() || modified || (shift && key != "Tab") {
            return false;
        }
        if key == "Tab" {
            let order = self.focus_order();
            let current = order.iter().position(|t| Some(*t) == self.focus);
            let next = match (current, shift) {
                (Some(0), true) | (None, true) => order.len() - 1,
                (Some(i), true) => i - 1,
                (Some(i), false) => (i + 1) % order.len(),
                (None, false) => 0,
            };
            self.set_focus(Some(order[next]));
            return true;
        }
        if let Some(Target::Control(i, CarouselControl::Navigation)) = self.focus {
            return self.models[i].navigation_key(key);
        }
        if matches!(key, "Enter" | " ") {
            if let Some(target) = self.focus {
                if !repeat {
                    self.armed_key = Some((key.into(), target));
                }
                return true;
            }
        }
        false
    }

    pub fn key_up(&mut self, key: &str) {
        if !self.reconcile_mount() {
            return;
        }
        if self
            .armed_key
            .as_ref()
            .is_some_and(|(armed, _)| armed == key)
        {
            let (_, target) = self.armed_key.take().unwrap();
            if self.focus == Some(target) {
                self.activate(target);
            }
        }
    }

    pub fn pointer_down(&mut self, point: Point) {
        if !self.reconcile_mount() {
            return;
        }
        self.pressed = self.hit(point);
        self.set_focus(self.pressed);
    }

    pub fn pointer_up(&mut self, point: Point) {
        if !self.reconcile_mount() {
            return;
        }
        if let Some(target) = self.pressed.take() {
            if self.hit(point) == Some(target) {
                self.activate(target);
            }
        }
    }

    pub fn cancel(&mut self) {
        self.pressed = None;
        self.armed_key = None;
        self.focus = None;
        for model in &mut self.models {
            model.blur();
        }
    }

    pub fn cancel_pointer(&mut self) {
        self.pressed = None;
    }

    fn hit(&self, point: Point) -> Option<Target> {
        self.hits
            .iter()
            .rev()
            .find(|(_, r)| rect_contains(*r, point))
            .map(|(t, _)| *t)
    }

    pub fn target_rect(&self, target: Target) -> Option<Rect> {
        if !self.mounted() {
            return None;
        }
        self.hits
            .iter()
            .find(|(t, _)| *t == target)
            .map(|(_, r)| *r)
    }

    fn host_button(
        &mut self,
        scene: &mut Scene,
        theme: &WgpuTheme,
        target: Target,
        rect: Rect,
        text: &str,
    ) {
        button(
            scene,
            rect,
            text,
            ButtonVariant::Outline,
            ButtonSize::Default,
            ButtonState::Idle,
            false,
            self.focus == Some(target),
            theme,
            false,
        );
        self.hits.push((target, rect));
    }

    fn paint(&mut self, scene: &mut Scene, rect: Rect, theme: &WgpuTheme) {
        self.hits.clear();
        let at = |x, y, w, h| {
            Rect::new(
                Point::new(rect.origin.x + x, rect.origin.y + y),
                Size::new(w, h),
            )
        };
        if rect.size.width < 700.0 || rect.size.height < 700.0 {
            self.cancel();
            label(
                scene,
                at(20.0, 20.0, 650.0, 40.0),
                "Enlarge the window to at least 700 x 700 logical pixels",
                theme.text_style(TextVariant::Body),
            );
            return;
        }
        self.recover_focus();
        self.host_button(
            scene,
            theme,
            Target::Before,
            at(20.0, 20.0, 220.0, 44.0),
            "Host before",
        );
        let rects = [
            at(20.0, 84.0, rect.size.width - 40.0, 200.0),
            at(20.0, 310.0, 320.0, 360.0),
        ];
        for (i, bounds) in rects.into_iter().enumerate() {
            let focus = match self.focus {
                Some(Target::Control(n, c)) if n == i => Some(c),
                _ => None,
            };
            let selected_focus = self.focus;
            let hits = &mut self.hits;
            let regions = carousel(
                scene,
                bounds,
                &self.models[i],
                focus,
                theme,
                |scene, selected, content| {
                    label(
                        scene,
                        Rect::new(content.origin, Size::new(content.size.width, 32.0)),
                        format!(
                            "{} slide {}",
                            if i == 0 {
                                "Horizontal clamped"
                            } else {
                                "Vertical looping"
                            },
                            selected + 1
                        ),
                        theme.text_style(TextVariant::Body),
                    );
                    let target = Target::Slide(i, selected);
                    let button_rect = Rect::new(
                        Point::new(content.origin.x, content.origin.y + 44.0),
                        Size::new(content.size.width.min(220.0), 44.0),
                    );
                    button(
                        scene,
                        button_rect,
                        "Slide host action",
                        ButtonVariant::Outline,
                        ButtonSize::Default,
                        ButtonState::Idle,
                        false,
                        selected_focus == Some(target),
                        theme,
                        false,
                    );
                    hits.push((target, button_rect));
                },
            )
            .unwrap();
            self.hits.extend([
                (
                    Target::Control(i, CarouselControl::Navigation),
                    regions.navigation,
                ),
                (
                    Target::Control(i, CarouselControl::Previous),
                    regions.previous.visual_rect,
                ),
                (
                    Target::Control(i, CarouselControl::Next),
                    regions.next.visual_rect,
                ),
            ]);
        }
        for (target, y, text) in [
            (Target::Disable, 330.0, "Disable / enable navigation"),
            (Target::Empty, 390.0, "Empty / restore slides"),
            (Target::Last, 450.0, "Host select last horizontal"),
            (Target::After, 510.0, "Host after"),
        ] {
            self.host_button(scene, theme, target, at(370.0, y, 300.0, 44.0), text);
        }
        label(
            scene,
            at(370.0, 580.0, 320.0, 75.0),
            format!(
                "Tab / Shift+Tab; Enter / Space\nHost actions: {} | Slide actions: {}",
                self.host_actions, self.slide_actions
            ),
            theme.text_style(TextVariant::Body),
        );
    }
}

struct RecipeRenderer {
    recipe: Rc<RefCell<Recipe>>,
    node: NodeId,
}
impl WgpuRenderable for RecipeRenderer {
    fn type_name(&self) -> &str {
        "carousel-native-recipe"
    }
    fn container_insets(&self, _: &Node, _: &serde_json::Value) -> Option<mikui_graphics::Insets> {
        Some(mikui_graphics::Insets::all(0.0))
    }
    fn render(
        &self,
        node: &Node,
        _: &serde_json::Value,
        ctx: &mut WgpuRenderCtx<'_>,
    ) -> Result<WgpuRenderOutcome, MikuiError> {
        // This is a singleton host composition, not a component factory.
        // Ignore additional matching nodes without painting or replacing hits.
        if node.id != self.node {
            return Ok(WgpuRenderOutcome::ChildrenHandled);
        }
        self.recipe.borrow_mut().paint(
            ctx.scene,
            Rect::new(
                Point::new(ctx.content_x, ctx.cursor_y),
                Size::new(
                    ctx.resolved_size
                        .unwrap()
                        .width
                        .min(ctx.scene.viewport.width),
                    ctx.resolved_size
                        .unwrap()
                        .height
                        .min(ctx.scene.viewport.height),
                ),
            ),
            ctx.theme,
        );
        Ok(WgpuRenderOutcome::ChildrenHandled)
    }
}

/// Register one isolated host composition through the existing extension seam.
/// The generic WgpuApp knows nothing about Carousel input or host focus.
pub fn app() -> (WgpuApp, Rc<RefCell<Recipe>>) {
    let recipe = Rc::new(RefCell::new(Recipe::default()));
    let mut tree = AppTree::new();
    let node = tree
        .push_custom(
            tree.root(),
            "carousel-native-recipe",
            serde_json::json!({}),
            "h-175",
        )
        .unwrap();
    let core = mikui_core::components::Mikui::with_tree(tree);
    let mut registry = WgpuRendererRegistry::with_defaults();
    registry.register(RecipeRenderer {
        recipe: recipe.clone(),
        node,
    });
    let mut app = WgpuApp::with_app_tree(core, registry);
    recipe.borrow_mut().mount = Some(Mount {
        node,
        core: Rc::downgrade(app.core().unwrap()),
        viewport: app.scene().viewport,
    });
    app.rebuild_scene_from_tree();
    (
        app.with_window_title("Carousel native recipe — #583"),
        recipe,
    )
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn input_boundaries_host_ownership_focus_recovery_and_registration() {
        let (mut app, recipe) = app();
        let mut r = recipe.borrow_mut();
        let nav = Target::Control(0, CarouselControl::Navigation);
        r.set_focus(Some(nav));
        assert!(r.key_down("ArrowLeft", false, false, false));
        assert_eq!(r.models[0].selected(), Some(0));
        assert!(!r.key_down("ArrowRight", false, true, false));
        assert!(!r.key_down("ArrowDown", false, false, false));
        assert!(r.key_down("End", false, false, false));
        assert_eq!(r.models[0].selected(), Some(2));
        let next = Target::Control(0, CarouselControl::Next);
        r.set_focus(Some(next));
        r.key_down("Enter", false, false, false);
        r.key_down("Enter", false, false, true);
        r.key_up("Enter");
        assert_eq!(r.models[0].selected(), Some(2));
        assert_eq!(r.focus, Some(next));
        r.set_focus(Some(Target::Slide(0, 2)));
        assert!(!r.key_down("Home", false, false, false));
        r.models[0].set_slide_count(1);
        r.recover_focus();
        assert_eq!(r.focus, Some(nav));
        assert!(r.models[0].is_focused());
        r.set_focus(Some(Target::Control(1, CarouselControl::Navigation)));
        assert!(r.key_down("ArrowUp", false, false, false));
        assert_eq!(r.models[1].selected(), Some(2));
        r.activate(Target::Disable);
        assert!(!r.key_down("ArrowDown", false, false, false));
        r.set_focus(Some(Target::After));
        r.key_down(" ", false, false, false);
        r.key_up(" ");
        assert_eq!(r.host_actions, 1);
        r.activate(Target::Empty);
        assert_eq!(r.models[0].selected(), None);
        assert!(!r
            .focus_order()
            .iter()
            .any(|t| matches!(t, Target::Slide(..))));
        drop(r);
        app.rebuild_scene_from_tree();
        assert!(!app.scene().primitives.is_empty());
        assert!(recipe.borrow().target_rect(Target::After).is_some());
    }

    #[test]
    fn pointer_release_tab_and_focus_loss_do_not_leak_activation() {
        let (mut app, recipe) = app();
        let mut r = recipe.borrow_mut();
        let before = r.target_rect(Target::Before).unwrap().center();
        r.pointer_down(before);
        r.pointer_up(Point::new(-1.0, -1.0));
        assert_eq!(r.host_actions, 0);
        r.pointer_down(before);
        r.pointer_up(before);
        assert_eq!(r.host_actions, 1);
        r.key_down("Enter", false, false, false);
        r.key_down("Tab", false, false, false);
        r.key_up("Enter");
        assert_eq!(r.host_actions, 1);
        assert_eq!(
            r.focus,
            Some(Target::Control(0, CarouselControl::Navigation))
        );
        r.key_down("Tab", true, false, false);
        assert_eq!(r.focus, Some(Target::Before));
        r.key_down("Enter", false, false, false);
        r.cancel();
        r.key_up("Enter");
        assert_eq!(r.host_actions, 1);
        drop(r);
        app.rebuild_scene_from_tree();
    }

    fn registered_node(recipe: &Rc<RefCell<Recipe>>) -> NodeId {
        recipe.borrow().mount.as_ref().unwrap().node
    }

    fn rebuild_host(app: &mut WgpuApp, recipe: &Rc<RefCell<Recipe>>) {
        app.rebuild_scene_from_tree();
        recipe.borrow_mut().sync_mount(app);
    }

    fn assert_torn_down(recipe: &Rc<RefCell<Recipe>>) {
        let r = recipe.borrow();
        assert!(r.hits.is_empty());
        assert!(r.focus.is_none());
        assert!(r.pressed.is_none());
        assert!(r.armed_key.is_none());
        assert!(r.models.iter().all(|model| !model.is_focused()));
        assert!(r.focus_order().is_empty());
    }

    #[test]
    fn hidden_mount_cancels_keyboard_and_pointer_before_release_and_remount() {
        for key in ["Enter", " "] {
            for ancestor in [false, true] {
                let (mut app, recipe) = app();
                let node = registered_node(&recipe);
                let hidden = if ancestor {
                    app.core().unwrap().borrow().tree().root()
                } else {
                    node
                };
                let after = recipe.borrow().target_rect(Target::After).unwrap().center();
                {
                    let mut r = recipe.borrow_mut();
                    r.pointer_down(after);
                    r.key_down(key, false, false, false);
                }
                app.core()
                    .unwrap()
                    .borrow_mut()
                    .tree_mut()
                    .set_class(hidden, "hidden")
                    .unwrap();
                // The normal walker skips the renderer entirely for this subtree.
                rebuild_host(&mut app, &recipe);
                assert_torn_down(&recipe);
                assert!(recipe.borrow().target_rect(Target::After).is_none());
                {
                    let mut r = recipe.borrow_mut();
                    assert!(!r.key_down("Tab", false, false, false));
                    r.key_up(key);
                    r.pointer_up(after);
                    r.pointer_down(after);
                    r.pointer_up(after);
                    r.activate(Target::After);
                    assert_eq!(r.host_actions, 0);
                }
                app.core()
                    .unwrap()
                    .borrow_mut()
                    .tree_mut()
                    .set_class(hidden, if ancestor { "" } else { "h-175" })
                    .unwrap();
                rebuild_host(&mut app, &recipe);
                let mut r = recipe.borrow_mut();
                assert!(r.target_rect(Target::After).is_some());
                assert!(r.focus.is_none());
                // A late release after remount must not resurrect the old press.
                r.key_up(key);
                r.pointer_up(after);
                assert_eq!(r.host_actions, 0);
                r.pointer_down(after);
                r.pointer_up(after);
                assert_eq!(r.host_actions, 1);
            }
        }
    }

    #[test]
    fn release_checks_live_mount_with_or_without_a_rebuild() {
        for rebuild in [false, true] {
            let (mut app, recipe) = app();
            let node = registered_node(&recipe);
            let after = recipe.borrow().target_rect(Target::After).unwrap().center();
            recipe.borrow_mut().pointer_down(after);
            recipe.borrow_mut().key_down("Enter", false, false, false);
            app.core()
                .unwrap()
                .borrow_mut()
                .tree_mut()
                .set_class(node, "hidden")
                .unwrap();
            if rebuild {
                app.rebuild_scene_from_tree();
            }
            // Exactly the reported press/hide/rebuild/release sequence, plus
            // a pre-paint mutation: neither needs explicit host synchronization.
            recipe.borrow_mut().key_up("Enter");
            recipe.borrow_mut().pointer_up(after);
            assert_torn_down(&recipe);
            assert_eq!(recipe.borrow().host_actions, 0);
        }
    }

    #[test]
    fn removal_and_reused_slot_never_adopt_the_old_recipe_or_press() {
        let (mut app, recipe) = app();
        let node = registered_node(&recipe);
        let after = recipe.borrow().target_rect(Target::After).unwrap().center();
        recipe.borrow_mut().pointer_down(after);
        recipe.borrow_mut().key_down(" ", false, false, false);
        let replacement = {
            let mut core = app.core().unwrap().borrow_mut();
            let tree = core.tree_mut();
            tree.remove_node(node).unwrap();
            tree.push_custom(
                tree.root(),
                "carousel-native-recipe",
                serde_json::json!({}),
                "h-175",
            )
            .unwrap()
        };
        assert_eq!(replacement.index(), node.index());
        assert_ne!(replacement, node);
        rebuild_host(&mut app, &recipe);
        assert_torn_down(&recipe);
        let mut r = recipe.borrow_mut();
        r.key_up(" ");
        r.pointer_up(after);
        r.pointer_down(after);
        r.pointer_up(after);
        assert_eq!(r.host_actions, 0);
        assert!(r.target_rect(Target::After).is_none());
        assert!(app.scene().primitives.is_empty());
    }

    #[test]
    fn duplicate_nodes_do_not_paint_or_replace_the_associated_nodes_hits() {
        let (mut app, recipe) = app();
        let node = registered_node(&recipe);
        let before = recipe.borrow().target_rect(Target::Before).unwrap();
        let primitives = app.scene().primitives.len();
        let duplicate = {
            let mut core = app.core().unwrap().borrow_mut();
            let tree = core.tree_mut();
            tree.push_custom(
                tree.root(),
                "carousel-native-recipe",
                serde_json::json!({}),
                "h-175",
            )
            .unwrap()
        };
        rebuild_host(&mut app, &recipe);
        assert_eq!(app.scene().primitives.len(), primitives);
        assert_eq!(recipe.borrow().target_rect(Target::Before), Some(before));
        {
            let mut r = recipe.borrow_mut();
            r.pointer_down(before.center());
            r.pointer_up(before.center());
            assert_eq!(r.host_actions, 1);
        }
        // A visible duplicate must not keep the singleton alive when its
        // associated node disappears, even when it occupies the same bounds.
        recipe.borrow_mut().key_down("Enter", false, false, false);
        app.core()
            .unwrap()
            .borrow_mut()
            .tree_mut()
            .set_class(node, "hidden")
            .unwrap();
        rebuild_host(&mut app, &recipe);
        assert_torn_down(&recipe);
        recipe.borrow_mut().key_up("Enter");
        assert_eq!(recipe.borrow().host_actions, 1);
        app.core()
            .unwrap()
            .borrow_mut()
            .tree_mut()
            .remove_node(duplicate)
            .unwrap();
    }

    #[test]
    fn responsive_ancestor_hide_blurs_navigation_and_blocks_input() {
        let (mut app, recipe) = app();
        let root = app.core().unwrap().borrow().tree().root();
        app.core()
            .unwrap()
            .borrow_mut()
            .tree_mut()
            .set_class(root, "hidden md:block")
            .unwrap();
        rebuild_host(&mut app, &recipe);
        recipe
            .borrow_mut()
            .set_focus(Some(Target::Control(0, CarouselControl::Navigation)));
        assert!(recipe.borrow().models[0].is_focused());
        app.set_surface_size(720, 720, 1.0);
        rebuild_host(&mut app, &recipe);
        assert_torn_down(&recipe);
        assert!(!recipe
            .borrow_mut()
            .key_down("ArrowRight", false, false, false));
        assert_eq!(recipe.borrow().models[0].selected(), Some(0));
        app.set_surface_size(1280, 720, 1.0);
        rebuild_host(&mut app, &recipe);
        assert!(recipe.borrow().focus.is_none());
        assert!(recipe.borrow_mut().key_down("Tab", false, false, false));
        assert_eq!(recipe.borrow().focus, Some(Target::Before));
    }
}
