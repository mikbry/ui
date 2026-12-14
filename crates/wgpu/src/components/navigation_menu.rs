//! Scene and retained projections for the shared Navigation Menu contract.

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

    #[cfg(all(feature = "winit", not(target_arch = "wasm32")))]
    pub(crate) fn into_model(self) -> (NavigationMenu, bool) {
        (self.model, self.rtl)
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
        let bounds = valid_bounds(rect);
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
        self.model.set_layout(layout(rect, count));
        scene.push_clip(rect);
        for (target, control) in
            control_regions(rect, count, self.rtl, self.model.targets(), self.focus)
        {
            self.paint_control(scene, target, control, theme);
        }
        scene.pop_clip();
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
        paint_control(
            scene,
            rect,
            &label,
            active,
            !enabled,
            self.focus == Some(target),
            ButtonState::Idle,
            theme,
        );
        if enabled {
            self.regions.push((target, rect));
        }
    }
}

pub(crate) fn valid_bounds(rect: Rect) -> bool {
    [
        rect.origin.x,
        rect.origin.y,
        rect.width_end(),
        rect.height_end(),
    ]
    .into_iter()
    .all(f32::is_finite)
        && rect.size.width >= 120.0
        && rect.size.height >= ROW
}

pub(crate) fn layout(rect: Rect, count: usize) -> NavigationLayout {
    if rect.size.width >= 120.0 * count as f32 && rect.size.height >= 2.0 * ROW {
        NavigationLayout::Horizontal
    } else {
        NavigationLayout::Vertical
    }
}

fn control_regions(
    rect: Rect,
    count: usize,
    rtl: bool,
    visible: impl Iterator<Item = NavigationTarget>,
    focus: Option<NavigationTarget>,
) -> Vec<(NavigationTarget, Rect)> {
    let mut regions = Vec::new();
    if count == 0 || !valid_bounds(rect) {
        return regions;
    }
    let horizontal = layout(rect, count) == NavigationLayout::Horizontal;
    let mut rows = (rect.size.height / ROW).floor() as usize;
    let mut row_y = rect.origin.y;
    let mut targets: Vec<_> = visible.collect();
    if horizontal {
        let width = rect.size.width / count as f32;
        for index in 0..count {
            let col = if rtl { count - 1 - index } else { index };
            regions.push((
                NavigationTarget::Item(index),
                Rect::new(
                    Point::new(rect.origin.x + col as f32 * width, row_y),
                    Size::new(width, ROW),
                ),
            ));
        }
        targets.retain(|target| matches!(target, NavigationTarget::Link { .. }));
        rows -= 1;
        row_y += ROW;
    }
    let start = targets
        .iter()
        .position(|target| Some(*target) == focus)
        .map_or(0, |index| (index + 1).saturating_sub(rows));
    for (row, &target) in targets.iter().skip(start).take(rows).enumerate() {
        let indent = if matches!(target, NavigationTarget::Link { .. }) {
            12.0
        } else {
            0.0
        };
        let x = if rtl {
            rect.origin.x
        } else {
            rect.origin.x + indent
        };
        regions.push((
            target,
            Rect::new(
                Point::new(x, row_y + row as f32 * ROW),
                Size::new(rect.size.width - indent, ROW),
            ),
        ));
    }
    regions
}

#[allow(clippy::too_many_arguments)]
fn paint_control(
    scene: &mut Scene,
    rect: Rect,
    label: &str,
    active: bool,
    disabled: bool,
    focused: bool,
    state: ButtonState,
    theme: &WgpuTheme,
) {
    scene.push_clip(rect);
    button(
        scene,
        rect.inset(crate::Insets::all(3.0)),
        label,
        if active {
            ButtonVariant::Secondary
        } else {
            ButtonVariant::Ghost
        },
        ButtonSize::Default,
        state,
        disabled,
        focused,
        theme,
        false,
    );
    scene.pop_clip();
}

pub(crate) mod retained;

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
