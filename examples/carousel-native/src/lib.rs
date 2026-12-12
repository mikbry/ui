//! Host input/focus recipe, deliberately outside the renderer and shared tree.
use std::{cell::RefCell, rc::Rc};

use mikui_core::{
    error::MikuiError,
    headless::{Carousel, CarouselOrientation, Focusable},
};
use mikui_runtime::{AppTree, Node};
use mikui_wgpu::{
    components::{button, carousel, label, CarouselControl},
    rect_contains, ButtonSize, ButtonState, ButtonVariant, Point, Rect, Scene, Size, TextVariant,
    WgpuApp, WgpuRenderCtx, WgpuRenderOutcome, WgpuRenderable, WgpuRendererRegistry, WgpuTheme,
};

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

pub struct Recipe {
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
    pub fn set_focus(&mut self, target: Option<Target>) {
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
                self.set_focus(Some(Target::Control(i, CarouselControl::Navigation)));
            }
        }
    }

    pub fn activate(&mut self, target: Target) {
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
        if modified || (shift && key != "Tab") {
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
        self.pressed = self.hit(point);
        self.set_focus(self.pressed);
    }

    pub fn pointer_up(&mut self, point: Point) {
        if let Some(target) = self.pressed.take() {
            if self.hit(point) == Some(target) {
                self.activate(target);
            }
        }
    }

    pub fn cancel(&mut self) {
        self.pressed = None;
        self.set_focus(None);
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

struct RecipeRenderer(Rc<RefCell<Recipe>>);
impl WgpuRenderable for RecipeRenderer {
    fn type_name(&self) -> &str {
        "carousel-native-recipe"
    }
    fn container_insets(&self, _: &Node, _: &serde_json::Value) -> Option<mikui_wgpu::Insets> {
        Some(mikui_wgpu::Insets::all(0.0))
    }
    fn render(
        &self,
        _: &Node,
        _: &serde_json::Value,
        ctx: &mut WgpuRenderCtx<'_>,
    ) -> Result<WgpuRenderOutcome, MikuiError> {
        self.0.borrow_mut().paint(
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
    tree.push_custom(
        tree.root(),
        "carousel-native-recipe",
        serde_json::json!({}),
        "h-175",
    )
    .unwrap();
    let core = mikui_core::components::Mikui::with_tree(tree);
    let mut registry = WgpuRendererRegistry::with_defaults();
    registry.register(RecipeRenderer(recipe.clone()));
    let mut app = WgpuApp::with_app_tree(core, registry);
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
}
