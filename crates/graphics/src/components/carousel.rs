//! Manual single-slide scene projection of the headless Carousel (#583).
//!
//! The host owns the model, focus, input routing and slide contents. Only the
//! selected slide callback runs; inactive slides emit neither paint nor hits.
//! Route navigation keys only from `Navigation`, and activation only from the
//! corresponding control. Keep previous/next in the host's focus order even
//! at boundaries; the headless model blocks unavailable actions.

use mikui_core::headless::{Carousel, CarouselOrientation, HeadlessComponent};

use super::{button, card, ButtonRegions};
use crate::{ButtonSize, ButtonState, ButtonVariant, Insets, Point, Rect, Scene, Size, WgpuTheme};

/// Local focus targets. Slide descendants and surrounding controls belong to
/// the host, which must blur the model when navigation loses focus.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum CarouselControl {
    Navigation,
    Previous,
    Next,
}

/// Logical regions from this paint pass. Boundary/disabled buttons retain
/// their `visual_rect`, but have no actionable `hit_rect`. Hosts can use
/// `visual_rect` for focus placement while delegating actions to the model.
#[derive(Debug, Clone, Copy)]
pub struct CarouselRegions {
    pub navigation: Rect,
    pub previous: ButtonRegions,
    pub next: ButtonRegions,
    pub viewport: Rect,
}

/// Paint navigation, previous/next controls and one clipped slide. The callback
/// receives the model's selected index and content rect. No callback runs for
/// an empty model. English control labels/instructions are supplied here.
///
/// `None` suppresses paint and interaction when bounds are non-finite or too
/// small (280×180 horizontal, 180×280 vertical). Use fresh returned regions
/// after every resize. Focus rings need a few pixels of host-side clearance.
/// This is scene composition, without a shared-tree schema or native AX nodes.
pub fn carousel(
    scene: &mut Scene,
    rect: Rect,
    model: &Carousel,
    focus: Option<CarouselControl>,
    theme: &WgpuTheme,
    mut slide: impl FnMut(&mut Scene, usize, Rect),
) -> Option<CarouselRegions> {
    let vertical = model.state().orientation == CarouselOrientation::Vertical;
    let Size { width, height } = rect.size;
    if ![rect.origin.x, rect.origin.y, width, height]
        .iter()
        .all(|n| n.is_finite())
        || width < if vertical { 180.0 } else { 280.0 }
        || height < if vertical { 280.0 } else { 180.0 }
    {
        return None;
    }
    let x = rect.origin.x;
    let y = rect.origin.y;
    let navigation = Rect::new(Point::new(x, y), Size::new(width, 44.0));
    let body = Rect::new(Point::new(x, y + 56.0), Size::new(width, height - 56.0));
    let (previous, viewport, next) = if vertical {
        (
            Rect::new(body.origin, Size::new(width, 44.0)),
            Rect::new(
                Point::new(x, body.origin.y + 56.0),
                Size::new(width, body.size.height - 112.0),
            ),
            Rect::new(Point::new(x, y + height - 44.0), Size::new(width, 44.0)),
        )
    } else {
        (
            Rect::new(body.origin, Size::new(88.0, 44.0)),
            Rect::new(
                Point::new(x + 100.0, body.origin.y),
                Size::new(width - 200.0, body.size.height),
            ),
            Rect::new(
                Point::new(x + width - 88.0, body.origin.y),
                Size::new(88.0, 44.0),
            ),
        )
    };
    let position = model.selected().map_or_else(
        || "No slides".into(),
        |i| format!("Slide {} of {}", i + 1, model.slide_count()),
    );
    let axis = if vertical { "Up/Down" } else { "Left/Right" };
    button(
        scene,
        navigation,
        &format!("{position} | {axis}, Home/End"),
        ButtonVariant::Outline,
        ButtonSize::Default,
        ButtonState::Idle,
        model.is_disabled(),
        focus == Some(CarouselControl::Navigation),
        theme,
        false,
    );
    let previous = button(
        scene,
        previous,
        "Previous",
        ButtonVariant::Outline,
        ButtonSize::Default,
        ButtonState::Idle,
        !model.can_previous(),
        focus == Some(CarouselControl::Previous),
        theme,
        false,
    );
    let next = button(
        scene,
        next,
        "Next",
        ButtonVariant::Outline,
        ButtonSize::Default,
        ButtonState::Idle,
        !model.can_next(),
        focus == Some(CarouselControl::Next),
        theme,
        false,
    );
    let mut chrome = theme.card();
    // #1240: no blend space in scope; the native default, solved against this
    // card's own fill over the theme `surface`.
    chrome.stroke = crate::theme::stroke_for_blend_space(
        chrome.stroke,
        chrome.fill,
        theme.tokens.surface,
        super::BlendSpace::Linear,
    );
    card(scene, viewport, chrome);
    let content = viewport.inset(Insets::all(8.0));
    scene.push_clip(content);
    if let Some(selected) = model.selected() {
        slide(scene, selected, content);
    }
    scene.pop_clip();
    Some(CarouselRegions {
        navigation,
        previous,
        next,
        viewport: content,
    })
}

#[cfg(test)]
mod tests {
    use super::*;
    use mikui_core::headless::Focusable;

    #[test]
    fn projection_keeps_model_ownership_and_only_invokes_selected_slide() {
        let mut model = Carousel::builder().slide_count(3).selected(1).build();
        model.focus();
        let mut scene = Scene::new(Size::new(600.0, 400.0));
        let rect = Rect::new(Point::new(10.0, 10.0), Size::new(560.0, 300.0));
        let before = *model.state();
        let mut painted = Vec::new();
        let regions = carousel(
            &mut scene,
            rect,
            &model,
            Some(CarouselControl::Navigation),
            &WgpuTheme::default(),
            |_, i, _| painted.push(i),
        )
        .unwrap();
        assert_eq!(painted, [1]);
        assert_eq!(*model.state(), before);
        assert!(regions.previous.hit_rect.is_some());
        assert!(regions.next.hit_rect.is_some());
        assert!(regions.previous.visual_rect.origin.x < regions.viewport.origin.x);
        assert!(regions.next.visual_rect.origin.x > regions.viewport.origin.x);
    }

    #[test]
    fn vertical_boundaries_disabled_empty_and_invalid_bounds() {
        let mut model = Carousel::builder()
            .slide_count(2)
            .orientation(CarouselOrientation::Vertical)
            .build();
        let mut scene = Scene::new(Size::new(400.0, 500.0));
        let rect = Rect::new(Point::new(0.0, 0.0), Size::new(300.0, 400.0));
        for (disabled, count) in [(false, 2), (true, 2), (false, 1), (false, 0)] {
            model.set_disabled(disabled);
            model.set_slide_count(count);
            let mut painted = Vec::new();
            let r = carousel(
                &mut scene,
                rect,
                &model,
                Some(CarouselControl::Previous),
                &WgpuTheme::default(),
                |_, i, _| painted.push(i),
            )
            .unwrap();
            assert!(r.previous.hit_rect.is_none());
            assert_eq!(r.next.hit_rect.is_some(), !disabled && count > 1);
            assert!(r.previous.visual_rect.origin.y < r.viewport.origin.y);
            assert!(r.next.visual_rect.origin.y > r.viewport.origin.y);
            assert_eq!(painted, model.selected().into_iter().collect::<Vec<_>>());
        }
        for size in [
            Size::new(1.0, 1.0),
            Size::new(f32::NAN, 400.0),
            Size::new(300.0, f32::INFINITY),
        ] {
            let before = scene.primitives.len();
            assert!(carousel(
                &mut scene,
                Rect::new(rect.origin, size),
                &model,
                None,
                &WgpuTheme::default(),
                |_, _, _| panic!("hidden")
            )
            .is_none());
            assert_eq!(scene.primitives.len(), before);
        }
    }
}
