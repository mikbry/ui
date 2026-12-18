//! Isolated host recipe through the existing WGPU renderer registry. The app
//! owns input/focus; backend composition and the shared tree remain independent.
use mikui_core::{
    error::MikuiError,
    headless::{Calendar, CalendarDate, CalendarRange, Focusable, HeadlessComponent},
};
use mikui_graphics::{
    components::{calendar, CalendarControl, CalendarRegions},
    rect_contains, Point, Rect, Scene, Size, WgpuApp, WgpuRenderCtx, WgpuRenderOutcome,
    WgpuRenderable, WgpuRendererRegistry, WgpuTheme,
};
use mikui_runtime::{AppTree, Node, NodeId, NodeKind};
use std::{
    cell::RefCell,
    rc::{Rc, Weak},
};

pub fn model() -> Calendar {
    let d = |m, day| CalendarDate::new(2024, m, day).unwrap();
    Calendar::new(d(1, 31), CalendarRange::new(d(1, 15), d(3, 3)).unwrap())
}
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
enum Action {
    Previous,
    Next,
    Date(CalendarDate),
}
struct Mount {
    node: NodeId,
    core: Weak<RefCell<mikui_core::components::Mikui>>,
    viewport: Size,
}
pub struct Recipe {
    pub model: Calendar,
    pub focus: Option<CalendarControl>,
    regions: Option<CalendarRegions>,
    mount: Option<Mount>,
    pressed: Option<Action>,
    armed: Option<(String, CalendarControl, CalendarDate)>,
}
impl Default for Recipe {
    fn default() -> Self {
        Self {
            model: model(),
            focus: None,
            regions: None,
            mount: None,
            pressed: None,
            armed: None,
        }
    }
}
impl Recipe {
    fn mounted(&self) -> bool {
        let Some(mount) = &self.mount else {
            return false;
        };
        let Some(core) = mount.core.upgrade() else {
            return false;
        };
        let core = core.borrow();
        core.tree().get(mount.node).is_some_and(|node| matches!(&node.kind,NodeKind::Custom { type_name,.. } if type_name == "calendar-native-recipe"))
            && !core.tree().is_hidden_at_viewport(mount.node,mount.viewport.width)
            && mount.viewport.width >= 376.0 && mount.viewport.height >= 400.0
    }
    fn ready(&mut self) -> bool {
        if !self.mounted() {
            self.regions = None;
            self.cancel();
        }
        self.regions.is_some()
    }
    pub fn sync_mount(&mut self, app: &WgpuApp) {
        if let Some(mount) = &mut self.mount {
            mount.viewport = app.scene().viewport;
        }
        self.ready();
    }
    pub fn set_focus(&mut self, focus: Option<CalendarControl>) {
        if !self.ready() {
            return;
        }
        self.armed = None;
        self.focus = focus;
        self.model.blur();
        if focus == Some(CalendarControl::Day) {
            self.model.focus();
        }
    }
    pub fn key_down(&mut self, key: &str, shift: bool, modified: bool, repeat: bool) -> bool {
        if !self.ready() || modified || (shift && key != "Tab") {
            return false;
        }
        if key == "Tab" {
            let order = [
                CalendarControl::Previous,
                CalendarControl::Day,
                CalendarControl::Next,
            ];
            let index = order.iter().position(|c| Some(*c) == self.focus);
            let next = match (index, shift) {
                (None, false) => 0,
                (None, true) => 2,
                (Some(i), true) => (i + 2) % 3,
                (Some(i), false) => (i + 1) % 3,
            };
            self.set_focus(Some(order[next]));
            return true;
        }
        if matches!(key, "Enter" | " ") {
            if let Some(focus) = self.focus {
                if !repeat {
                    self.armed = Some((key.into(), focus, self.model.state().active));
                }
                return true;
            }
        }
        if self.focus == Some(CalendarControl::Day) {
            self.armed = None;
            let before = *self.model.state();
            let consumed = self.model.navigation_key(key);
            if *self.model.state() != before {
                self.regions = None;
            }
            return consumed;
        }
        false
    }
    pub fn key_up(&mut self, key: &str) {
        if !self.ready() {
            return;
        }
        if self
            .armed
            .as_ref()
            .is_some_and(|(armed, _, _)| armed == key)
        {
            let (_, focus, date) = self.armed.take().unwrap();
            if self.focus == Some(focus) && self.model.state().active == date {
                self.activate(match focus {
                    CalendarControl::Previous => Action::Previous,
                    CalendarControl::Next => Action::Next,
                    CalendarControl::Day => Action::Date(date),
                });
            }
        }
    }
    fn activate(&mut self, action: Action) {
        match action {
            Action::Previous => self.model.previous(),
            Action::Next => self.model.next(),
            Action::Date(date) => {
                self.model.select(date);
            }
        }
        // A model mutation invalidates geometry until the next registered paint.
        self.regions = None;
    }
    fn hit(&self, point: Point) -> Option<Action> {
        let r = self.regions.as_ref()?;
        if r.previous.hit_rect.is_some_and(|r| rect_contains(r, point)) {
            return Some(Action::Previous);
        }
        if r.next.hit_rect.is_some_and(|r| rect_contains(r, point)) {
            return Some(Action::Next);
        }
        r.days
            .iter()
            .find(|day| day.button.hit_rect.is_some_and(|r| rect_contains(r, point)))
            .map(|day| Action::Date(day.date))
    }
    pub fn pointer_down(&mut self, point: Point) {
        if !self.ready() {
            return;
        }
        let action = self.hit(point);
        let focus = action.map(|action| match action {
            Action::Previous => CalendarControl::Previous,
            Action::Next => CalendarControl::Next,
            Action::Date(date) => {
                self.model.focus_date(date);
                CalendarControl::Day
            }
        });
        self.set_focus(focus);
        self.pressed = action;
    }
    pub fn pointer_up(&mut self, point: Point) {
        if !self.ready() {
            return;
        }
        if let Some(action) = self.pressed.take() {
            if self.hit(point) == Some(action) {
                self.activate(action);
            }
        }
    }
    pub fn cancel_pointer(&mut self) {
        self.pressed = None;
    }
    pub fn cancel(&mut self) {
        self.cancel_pointer();
        self.armed = None;
        self.focus = None;
        self.model.blur();
    }
    pub fn regions(&self) -> Option<&CalendarRegions> {
        if self.mounted() {
            self.regions.as_ref()
        } else {
            None
        }
    }
    fn paint(&mut self, scene: &mut Scene, rect: Rect, theme: &WgpuTheme) {
        self.regions = calendar(scene, rect, &self.model, self.focus, theme);
        if self.regions.is_none() {
            self.cancel();
        }
    }
}
struct RecipeRenderer {
    recipe: Rc<RefCell<Recipe>>,
    node: NodeId,
}
impl WgpuRenderable for RecipeRenderer {
    fn type_name(&self) -> &str {
        "calendar-native-recipe"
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
        if node.id == self.node {
            let size = ctx.resolved_size.unwrap();
            let width = size.width.min(ctx.scene.viewport.width) - 40.0;
            let height = size.height.min(ctx.scene.viewport.height) - 40.0;
            self.recipe.borrow_mut().paint(
                ctx.scene,
                Rect::new(
                    Point::new(ctx.content_x + 20.0, ctx.cursor_y + 20.0),
                    Size::new(width, height),
                ),
                ctx.theme,
            );
        }
        Ok(WgpuRenderOutcome::ChildrenHandled)
    }
}
pub fn app() -> (WgpuApp, Rc<RefCell<Recipe>>) {
    let recipe = Rc::new(RefCell::new(Recipe::default()));
    let mut tree = AppTree::new();
    let node = tree
        .push_custom(
            tree.root(),
            "calendar-native-recipe",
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
    (app.with_window_title("Calendar — #583"), recipe)
}

#[cfg(test)]
mod tests {
    use super::*;
    #[test]
    fn registered_host_input_crosses_month_and_cancels_stale_activation() {
        let (mut app, r) = app();
        r.borrow_mut().set_focus(Some(CalendarControl::Day));
        assert!(r.borrow_mut().key_down("ArrowRight", false, false, false));
        assert_eq!(
            r.borrow().model.state().active,
            CalendarDate::new(2024, 2, 1).unwrap()
        );
        r.borrow_mut().key_down("Enter", false, false, false);
        r.borrow_mut().cancel();
        r.borrow_mut().key_up("Enter");
        assert_eq!(r.borrow().model.selected(), None);
        app.rebuild_scene_from_tree();
        let point = r
            .borrow()
            .regions()
            .unwrap()
            .days
            .iter()
            .find(|d| d.date.day() == 8)
            .unwrap()
            .button
            .visual_rect
            .center();
        r.borrow_mut().pointer_down(point);
        r.borrow_mut().pointer_up(Point::new(-1.0, -1.0));
        assert_eq!(r.borrow().model.selected(), None);
        r.borrow_mut().pointer_down(point);
        r.borrow_mut().pointer_up(point);
        assert_eq!(r.borrow().model.selected(), CalendarDate::new(2024, 2, 8));
        app.rebuild_scene_from_tree();
        let node = r.borrow().mount.as_ref().unwrap().node;
        app.core()
            .unwrap()
            .borrow_mut()
            .tree_mut()
            .remove_node(node)
            .unwrap();
        r.borrow_mut().sync_mount(&app);
        assert!(!r.borrow_mut().key_down("ArrowRight", false, false, false));
        assert!(r.borrow().regions().is_none());
    }
}
