//! Manual scene projection for the shared Navigation Menu contract.

use mikui_core::headless::{
    NavigationItem, NavigationKey, NavigationLayout, NavigationMenu, NavigationOutcome,
    NavigationTarget,
};

use super::button;
use crate::{ButtonSize, ButtonState, ButtonVariant, Point, Rect, Scene, Size, WgpuTheme};

const ROW: f32 = 40.0;

/// A host-owned navigation surface. Paint before routing pointer input and
/// repaint after changing focus or state. Coordinates are logical scene units.
pub struct WgpuNavigationMenu {
    model: NavigationMenu,
    rtl: bool,
    focus: Option<NavigationTarget>,
    pressed: Option<NavigationTarget>,
    regions: Vec<(NavigationTarget, Rect)>,
    bounds: Option<Rect>,
}

impl WgpuNavigationMenu {
    pub fn new(mut model: NavigationMenu, rtl: bool) -> Self {
        model.dismiss(None);
        Self {
            model,
            rtl,
            focus: None,
            pressed: None,
            regions: Vec::new(),
            bounds: None,
        }
    }

    pub fn model(&self) -> &NavigationMenu {
        &self.model
    }

    pub fn focus(&self) -> Option<NavigationTarget> {
        self.focus
    }

    pub fn set_focus(&mut self, target: Option<NavigationTarget>) {
        self.focus = target.filter(|&target| self.bounds.is_some() && self.model.contains(target));
        self.model.focus_changed(self.focus);
        self.pressed = None;
    }

    pub fn tab(&mut self, reverse: bool) -> bool {
        self.set_focus(self.model.next_target(self.focus, reverse));
        self.focus.is_some()
    }

    pub fn key(&mut self, key: NavigationKey) -> NavigationOutcome {
        let outcome = match self.focus {
            Some(target) => self.model.key(target, key, self.rtl),
            None if key == NavigationKey::Escape => self.model.dismiss(None),
            None => NavigationOutcome::default(),
        };
        self.apply(outcome)
    }

    pub fn activate(&mut self) -> NavigationOutcome {
        let outcome = self
            .focus
            .map(|target| self.model.press(target))
            .unwrap_or_default();
        self.apply(outcome)
    }

    pub fn pointer_move(&mut self, point: Option<Point>) {
        if self.pressed.is_some() {
            return;
        }
        match point.and_then(|point| self.hit(point)) {
            Some(NavigationTarget::Item(index)) => self.model.hover(index, self.focus),
            Some(NavigationTarget::Link { .. }) => {}
            None => self.model.pointer_left(),
        }
    }

    pub fn cancel_pointer(&mut self) {
        self.pressed = None;
        self.model.pointer_left();
    }

    pub fn pointer_down(&mut self, point: Point) {
        let target = self.hit(point);
        if target.is_none() {
            self.set_focus(None);
        }
        self.pressed = target;
    }

    pub fn pointer_up(&mut self, point: Point) -> NavigationOutcome {
        let Some(target) = self
            .pressed
            .take()
            .filter(|&target| self.hit(point) == Some(target))
        else {
            return NavigationOutcome::default();
        };
        self.set_focus(Some(target));
        let outcome = self.model.press(target);
        self.apply(outcome)
    }

    fn apply(&mut self, outcome: NavigationOutcome) -> NavigationOutcome {
        if let Some(target) = outcome.focus {
            self.set_focus(Some(target));
        }
        outcome
    }

    fn hit(&self, point: Point) -> Option<NavigationTarget> {
        self.regions.iter().find_map(|&(target, rect)| {
            (self.model.contains(target)
                && point.x >= rect.origin.x
                && point.x < rect.width_end()
                && point.y >= rect.origin.y
                && point.y < rect.height_end())
            .then_some(target)
        })
    }

    /// Compact bounds stack groups and links. In short surfaces the visible
    /// rows follow keyboard focus, and offscreen links produce no hit region.
    pub fn paint(&mut self, scene: &mut Scene, rect: Rect, theme: &WgpuTheme) {
        self.regions.clear();
        let bounds = [
            rect.origin.x,
            rect.origin.y,
            rect.width_end(),
            rect.height_end(),
        ]
        .into_iter()
        .all(f32::is_finite)
            && rect.size.width >= 120.0
            && rect.size.height >= ROW;
        let next = bounds.then_some(rect);
        if self.bounds != next {
            self.bounds = next;
            self.pressed = None;
        }
        if !bounds {
            self.set_focus(None);
            return;
        }
        let count = self.model.items().len();
        let horizontal = rect.size.width >= 120.0 * count as f32 && rect.size.height >= 2.0 * ROW;
        self.model.set_layout(if horizontal {
            NavigationLayout::Horizontal
        } else {
            NavigationLayout::Vertical
        });

        let rows = (rect.size.height / ROW).floor() as usize;
        scene.push_clip(rect);
        if horizontal && count > 0 {
            let width = rect.size.width / count as f32;
            for index in 0..count {
                let col = if self.rtl { count - 1 - index } else { index };
                let control = Rect::new(
                    Point::new(rect.origin.x + col as f32 * width, rect.origin.y),
                    Size::new(width, ROW),
                );
                self.paint_control(scene, NavigationTarget::Item(index), control, theme);
            }
            let links: Vec<_> = self
                .model
                .targets()
                .filter(|target| matches!(target, NavigationTarget::Link { .. }))
                .collect();
            let panel = Rect::new(
                Point::new(rect.origin.x, rect.origin.y + ROW),
                Size::new(rect.size.width, rect.size.height - ROW),
            );
            self.paint_rows(scene, &links, panel, rows - 1, theme);
        } else {
            let targets: Vec<_> = self.model.targets().collect();
            self.paint_rows(scene, &targets, rect, rows, theme);
        }
        scene.pop_clip();
    }

    fn paint_rows(
        &mut self,
        scene: &mut Scene,
        targets: &[NavigationTarget],
        rect: Rect,
        rows: usize,
        theme: &WgpuTheme,
    ) {
        let focused = targets
            .iter()
            .position(|target| Some(*target) == self.focus);
        let start = focused.map_or(0, |index| (index + 1).saturating_sub(rows));
        for (row, &target) in targets.iter().skip(start).take(rows).enumerate() {
            let indent = if matches!(target, NavigationTarget::Link { .. }) {
                12.0
            } else {
                0.0
            };
            let x = if self.rtl {
                rect.origin.x
            } else {
                rect.origin.x + indent
            };
            let control = Rect::new(
                Point::new(x, rect.origin.y + row as f32 * ROW),
                Size::new(rect.size.width - indent, ROW),
            );
            self.paint_control(scene, target, control, theme);
        }
    }

    fn paint_control(
        &mut self,
        scene: &mut Scene,
        target: NavigationTarget,
        rect: Rect,
        theme: &WgpuTheme,
    ) {
        let Some(label) = self.model.label(target) else {
            return;
        };
        let (label, active) = match target {
            NavigationTarget::Item(index)
                if matches!(self.model.items()[index], NavigationItem::Group { .. }) =>
            {
                let open = self.model.open_group() == Some(index);
                (format!("{label} {}", if open { "−" } else { "+" }), open)
            }
            _ => (
                label.to_owned(),
                self.model.link(target).is_some_and(|link| link.current),
            ),
        };
        let enabled = self.model.contains(target);
        scene.push_clip(rect);
        button(
            scene,
            rect.inset(crate::Insets::all(3.0)),
            &label,
            if active {
                ButtonVariant::Secondary
            } else {
                ButtonVariant::Ghost
            },
            ButtonSize::Default,
            ButtonState::Idle,
            !enabled,
            self.focus == Some(target),
            theme,
            false,
        );
        scene.pop_clip();
        if enabled {
            self.regions.push((target, rect));
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use mikui_core::headless::NavigationLink;

    #[test]
    fn layout_hit_routing_and_keyboard_share_the_open_panel() {
        let mut menu = WgpuNavigationMenu::new(
            NavigationMenu::new(vec![
                NavigationItem::Group {
                    label: "Learn".into(),
                    links: vec![NavigationLink::new("Overview", "/overview")],
                },
                NavigationItem::Link(NavigationLink::new("About", "/about")),
            ]),
            false,
        );
        let mut scene = Scene::new(Size::new(400.0, 200.0));
        let theme = WgpuTheme::default();
        let wide = Rect::new(Point::new(0.0, 0.0), scene.viewport);
        let trigger = Point::new(50.0, 20.0);
        let link = Point::new(60.0, 60.0);
        menu.paint(&mut scene, wide, &theme);
        assert!(menu.hit(link).is_none());
        menu.pointer_move(Some(trigger));
        menu.paint(&mut scene, wide, &theme);
        assert_eq!(
            menu.hit(link),
            Some(NavigationTarget::Link { group: 0, index: 0 })
        );
        menu.pointer_down(trigger);
        assert_eq!(menu.pointer_up(trigger).activate, None);
        menu.paint(&mut scene, wide, &theme);
        menu.pointer_down(link);
        let outcome = menu.pointer_up(link);
        assert_eq!(
            outcome.activate,
            Some(NavigationTarget::Link { group: 0, index: 0 })
        );
        assert_eq!(menu.focus(), Some(NavigationTarget::Item(0)));
        assert!(menu.hit(link).is_none());

        let narrow = Rect::new(wide.origin, Size::new(140.0, 80.0));
        menu.paint(&mut scene, narrow, &theme);
        assert_eq!(menu.model().layout(), NavigationLayout::Vertical);
        menu.key(NavigationKey::Right);
        menu.paint(&mut scene, narrow, &theme);
        assert_eq!(
            menu.focus(),
            Some(NavigationTarget::Link { group: 0, index: 0 })
        );
        menu.key(NavigationKey::Escape);
        assert_eq!(menu.focus(), Some(NavigationTarget::Item(0)));
        menu.pointer_down(trigger);
        menu.paint(&mut scene, wide, &theme);
        assert!(
            !menu.pointer_up(trigger).handled,
            "resize cancels the old pointer press"
        );
    }
}
