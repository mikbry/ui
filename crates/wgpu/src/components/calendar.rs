//! One-month scene composition using normal button/label recipes. Hosts own
//! model, focus and input. No shared tree schema or native accessibility nodes.
use super::{button, label, ButtonRegions};
use crate::{
    ButtonSize, ButtonState, ButtonVariant, Point, Rect, Scene, Size, TextVariant, WgpuTheme,
};
use mikui_core::headless::{Calendar, CalendarDate, HeadlessComponent};

/// `Day` means the model's roving active date, including after month crossings.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum CalendarControl {
    Previous,
    Day,
    Next,
}
#[derive(Debug, Clone, Copy)]
pub struct CalendarDayRegion {
    pub date: CalendarDate,
    pub button: ButtonRegions,
}
#[derive(Debug, Clone)]
pub struct CalendarRegions {
    pub previous: ButtonRegions,
    pub next: ButtonRegions,
    pub days: Vec<CalendarDayRegion>,
}
/// Fresh regions are required after each model/viewport change. Disabled dates
/// paint but have no hit rect. Invalid or smaller than 336x360 bounds emit
/// nothing. Leave host clearance around the bounds for button focus rings.
pub fn calendar(
    scene: &mut Scene,
    rect: Rect,
    model: &Calendar,
    focus: Option<CalendarControl>,
    theme: &WgpuTheme,
) -> Option<CalendarRegions> {
    let Size { width, height } = rect.size;
    if ![rect.origin.x, rect.origin.y, width, height]
        .iter()
        .all(|n| n.is_finite())
        || width < 336.0
        || height < 360.0
    {
        return None;
    }
    let x = rect.origin.x;
    let y = rect.origin.y;
    let at = |x0, y0, w, h| Rect::new(Point::new(x + x0, y + y0), Size::new(w, h));
    let paint = |scene: &mut Scene, rect, text: &str, disabled, focused, selected| {
        button(
            scene,
            rect,
            text,
            if selected {
                ButtonVariant::Default
            } else {
                ButtonVariant::Outline
            },
            ButtonSize::Default,
            ButtonState::Idle,
            disabled,
            focused,
            theme,
            false,
        )
    };
    let previous = paint(
        scene,
        at(0.0, 0.0, 96.0, 40.0),
        "Previous",
        !model.can_previous(),
        focus == Some(CalendarControl::Previous),
        false,
    );
    let next = paint(
        scene,
        at(width - 96.0, 0.0, 96.0, 40.0),
        "Next",
        !model.can_next(),
        focus == Some(CalendarControl::Next),
        false,
    );
    let state = model.state();
    label(
        scene,
        at(100.0, 0.0, width - 200.0, 40.0),
        format!("{:04}-{:02}", state.month.year(), state.month.month()),
        theme.text_style(TextVariant::Body),
    );
    let cell_width = width / 7.0;
    let cell_height = (height - 72.0) / 6.0;
    for (i, name) in ["Mo", "Tu", "We", "Th", "Fr", "Sa", "Su"]
        .into_iter()
        .enumerate()
    {
        label(
            scene,
            at(i as f32 * cell_width, 44.0, cell_width, 24.0),
            name,
            theme.text_style(TextVariant::Body),
        );
    }
    let mut days = Vec::new();
    for (i, date) in model.cells().into_iter().enumerate() {
        if let Some(date) = date {
            let rect = at(
                (i % 7) as f32 * cell_width,
                72.0 + (i / 7) as f32 * cell_height,
                cell_width - 4.0,
                cell_height - 4.0,
            );
            let button = paint(
                scene,
                rect,
                &date.day().to_string(),
                model.is_date_disabled(date),
                focus == Some(CalendarControl::Day) && date == state.active,
                Some(date) == state.selected,
            );
            days.push(CalendarDayRegion { date, button });
        }
    }
    Some(CalendarRegions {
        previous,
        next,
        days,
    })
}

#[cfg(test)]
mod tests {
    use super::*;
    use mikui_core::headless::CalendarRange;
    #[test]
    fn normal_recipes_respect_disabled_days_and_invalid_geometry() {
        let d = |day| CalendarDate::new(2024, 2, day).unwrap();
        let mut model = Calendar::new(d(15), CalendarRange::new(d(10), d(20)).unwrap());
        let mut scene = Scene::new(Size::new(500.0, 500.0));
        let rect = Rect::new(Point::new(10.0, 10.0), Size::new(350.0, 380.0));
        let theme = WgpuTheme::default();
        let before = *model.state();
        let r = calendar(&mut scene, rect, &model, Some(CalendarControl::Day), &theme).unwrap();
        assert_eq!(*model.state(), before);
        assert_eq!(r.days.len(), 29);
        assert!(r.previous.hit_rect.is_none() && r.next.hit_rect.is_none());
        for day in r.days {
            assert_eq!(
                day.button.hit_rect.is_some(),
                (10..=20).contains(&day.date.day())
            );
        }
        model.set_disabled(true);
        assert!(calendar(&mut scene, rect, &model, None, &theme)
            .unwrap()
            .days
            .iter()
            .all(|day| day.button.hit_rect.is_none()));
        for size in [
            Size::new(1.0, 1.0),
            Size::new(f32::NAN, 400.0),
            Size::new(400.0, f32::INFINITY),
        ] {
            let count = scene.primitives.len();
            assert!(calendar(
                &mut scene,
                Rect::new(rect.origin, size),
                &model,
                None,
                &theme
            )
            .is_none());
            assert_eq!(count, scene.primitives.len());
        }
    }
}
