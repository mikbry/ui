//! `toggle` — pill track + sliding thumb, two-state on/off switch.
//!
//! Draws a rounded pill track and a circular thumb that sits at the track's
//! left edge when off and its right edge when on. The caller supplies the
//! outer `rect`; the widget draws everything and returns a [`ToggleRegions`]
//! so the caller can hit-test (the expanded `hit_rect`) and assert on the
//! thumb position in tests.
//!
//! Keyboard/gamepad operability (issue #190) is delivered by
//! [`mikui_core::headless::Toggle`] — its `handle_key_down` already flips
//! `checked` on `" "` / `"Enter"`, and is the hook a future gamepad-button
//! mapping (#203) would call into. This widget only renders whatever
//! `checked` the caller currently holds each frame; like every other widget
//! in this module, it owns no keyboard logic itself (the renderer is
//! immediate-mode and keeps no component tree between frames).
//!
//! With `slug`, the thumb and eligible whole-pixel track use Card's rounded
//! fill and inset border geometry. The track still paints before the thumb.
//! Bitmap builds keep both authored quads.

use crate::tessellation::map_align;
use crate::theme::ToggleStyle;
use crate::types::{CornerRadii, Point, Quad, Rect, Scene, Size, Stroke, TextAlign};
use mikui_text::{FontId, HintingMode, LayoutSpec, TextSystem, VariationSettings};

use super::{
    label,
    rounded_chrome::{emit_rounded_chrome, emit_whole_pixel_chrome},
};

#[cfg(test)]
#[path = "toggle_chrome_tests.rs"]
mod chrome_tests;

/// Horizontal gap between the track's right edge and the label, shared by
/// [`toggle_with_label`]'s render-time layout and `walker::measure_custom`'s
/// layout-time width reservation.
pub const TOGGLE_LABEL_GAP_PX: f32 = 6.0;

/// Real glyph-measured width of `text` at `font_size_px`/`line_height_px`,
/// against the same `&dyn TextSystem` + `FontId` the caller's render pass
/// actually paints this label with (#580/#598 review follow-up) — both
/// [`toggle_with_label`]'s own `label_rect` sizing and
/// `walker::measure_custom`'s `"toggle"` arm call this, so neither can
/// drift from what the other reserves/paints. Replaces a flat
/// `chars().count() * font_size_px * 0.6` per-glyph average that
/// undershot the bundled Lato font's real advance widths badly enough
/// that an ordinary label like "On" (15.6px under the old formula) was
/// narrower than Lato's own advance for those two glyphs, forcing
/// `slug_text`'s box-too-narrow ellipsis/truncation fallback despite
/// ample available space. Mirrors `walker::WgpuLeafMeasure::
/// measure_sized_text`'s own single-line reduction: `run.origin_x_px +
/// max(glyph.x_px + glyph.x_advance_px)` per run, maxed across runs — not
/// a naive sum of advances, which overcounts once a line splits into more
/// than one run (#311).
pub(crate) fn measure_label_width(
    text_system: &dyn TextSystem,
    font_id: FontId,
    font_size_px: f32,
    line_height_px: f32,
    text: &str,
) -> f32 {
    let spec = LayoutSpec {
        font_id,
        font_generation: 0,
        font_size_px,
        line_height_px: line_height_px.max(font_size_px),
        align: map_align(TextAlign::Start),
        max_lines: None,
        hinting: HintingMode::None,
        variations: VariationSettings::empty(),
        synthesis_flags: 0,
    };
    let runs = text_system.layout(text, &spec, None);
    runs.iter()
        .map(|run| {
            let run_extent = run
                .glyphs
                .iter()
                .map(|g| g.x_px + g.x_advance_px)
                .fold(0.0_f32, f32::max);
            run.origin_x_px + run_extent
        })
        .fold(0.0_f32, f32::max)
        .max(1.0)
}

/// Return value of [`toggle`]. `hit_rect` is the rect the caller should push
/// into their `PanelLayout<T>` (expanded on every side for easier clicking);
/// `thumb_rect` is useful for tests and debugging. `label_rect` is `None`
/// unless drawn via [`toggle_with_label`].
#[derive(Debug, Clone, Copy, PartialEq)]
pub struct ToggleRegions {
    pub track_rect: Rect,
    pub hit_rect: Rect,
    pub thumb_rect: Rect,
    pub label_rect: Option<Rect>,
}

/// Two-state on/off switch — a pill track with a thumb that sits left (off)
/// or right (on). The caller supplies the outer `rect`; the widget draws
/// everything and returns the regions to hit-test.
pub fn toggle(scene: &mut Scene, rect: Rect, checked: bool, style: &ToggleStyle) -> ToggleRegions {
    let track_fill = if checked {
        style.on_fill
    } else {
        style.off_fill
    };
    emit_whole_pixel_chrome(
        scene,
        Quad {
            rect,
            fill: track_fill,
            corner_radii: CornerRadii::all(rect.size.height * 0.5),
            stroke: Some(Stroke {
                color: style.track_stroke,
                width: style.track_stroke_width,
            }),
        },
    );

    let thumb_diameter = (rect.size.height - style.thumb_inset * 2.0).max(0.0);
    let thumb_y = rect.origin.y + style.thumb_inset;
    let thumb_x = if checked {
        rect.origin.x + rect.size.width - style.thumb_inset - thumb_diameter
    } else {
        rect.origin.x + style.thumb_inset
    };
    let thumb_rect = Rect::new(
        Point::new(thumb_x, thumb_y),
        Size::new(thumb_diameter, thumb_diameter),
    );
    emit_rounded_chrome(
        scene,
        Quad {
            rect: thumb_rect,
            fill: style.thumb_fill,
            corner_radii: CornerRadii::all(thumb_diameter * 0.5),
            stroke: Some(Stroke {
                color: style.thumb_stroke,
                width: 1.0,
            }),
        },
    );

    ToggleRegions {
        track_rect: rect,
        hit_rect: rect.expand(style.hit_padding),
        thumb_rect,
        label_rect: None,
    }
}

/// Same as [`toggle`], plus an optional label painted to the right of the
/// track (issue #580's "Toggle doesn't paint its label on wgpu" gap).
/// `toggle` itself is unchanged for existing call sites; pass `None` (or
/// an empty string) here to recover identical output to calling [`toggle`]
/// directly.
///
/// When a non-empty label is drawn, `hit_rect` widens to cover it too —
/// matching `mikui-web`'s native `<label>` wrapper, where clicking the
/// text also toggles the control.
///
/// `text_system`/`font_id` are the same pair the caller's render pass
/// paints this label with (#580/#598 review follow-up) — `measure_label_width` uses
/// them to size `label_rect` against the label's real glyph widths,
/// instead of a flat per-glyph average that could size it too narrow for
/// what the paint pipeline then clips to.
pub fn toggle_with_label(
    scene: &mut Scene,
    rect: Rect,
    checked: bool,
    label_text: Option<&str>,
    style: &ToggleStyle,
    text_system: &dyn TextSystem,
    font_id: FontId,
) -> ToggleRegions {
    let regions = toggle(scene, rect, checked, style);

    let Some(text) = label_text.filter(|t| !t.is_empty()) else {
        return regions;
    };

    let label_height = style.label_style.line_height_px;
    let label_width = measure_label_width(
        text_system,
        font_id,
        style.label_style.font_size_px,
        style.label_style.line_height_px,
        text,
    );
    let label_rect = Rect::new(
        Point::new(
            rect.origin.x + rect.size.width + style.label_gap,
            rect.origin.y + (rect.size.height - label_height) * 0.5,
        ),
        Size::new(label_width, label_height),
    );
    label(scene, label_rect, text, style.label_style);

    let left = regions.hit_rect.origin.x.min(label_rect.origin.x);
    let top = regions.hit_rect.origin.y.min(label_rect.origin.y);
    let right = regions.hit_rect.width_end().max(label_rect.width_end());
    let bottom = regions.hit_rect.height_end().max(label_rect.height_end());

    ToggleRegions {
        hit_rect: Rect::new(Point::new(left, top), Size::new(right - left, bottom - top)),
        label_rect: Some(label_rect),
        ..regions
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::theme::WgpuTheme;
    use crate::types::{Primitive, Size};
    use mikui_core::headless::{HeadlessComponent, KeyboardInteractable, Toggle as HeadlessToggle};
    use mikui_text::BitmapTextSystem;

    fn rect() -> Rect {
        Rect::new(Point::new(10.0, 10.0), Size::new(40.0, 20.0))
    }

    /// #580/#598 review follow-up: the flat per-glyph average this helper replaces
    /// (`chars().count() * font_size_px * 0.6`) reserved only 15.6px for
    /// "On" at 13px — narrower than the bundled Lato font's own advance
    /// for those two glyphs, which is what forced the box-too-narrow
    /// ellipsis fallback despite ample available space. Proves the real
    /// measurement is wider than that broken reservation, by a margin no
    /// rounding noise could produce by accident.
    #[test]
    fn measure_label_width_exceeds_the_old_flat_approximation_for_lato() {
        use mikui_text::CompositeTextSystem;

        const LATO: &[u8] =
            include_bytes!("../../../../crates/text/tests/fixtures/lato/Lato-Regular.ttf");
        let mut text_system = CompositeTextSystem::new();
        let font_id = text_system
            .register_sfnt_face(std::sync::Arc::from(LATO.to_vec().into_boxed_slice()), 0)
            .expect("Lato registers");

        let real_width = measure_label_width(&text_system, font_id, 13.0, 18.0, "On");
        let old_flat_approximation = 2.0 * 13.0 * 0.6;
        assert!(
            real_width > old_flat_approximation + 1.0,
            "Lato's real advance for \"On\" at 13px ({real_width}px) must \
             exceed the old flat approximation ({old_flat_approximation}px) \
             by more than rounding noise — otherwise this test can't tell \
             the fix apart from the bug it replaces"
        );
    }

    #[test]
    fn thumb_sits_left_when_off_and_right_when_on() {
        let theme = WgpuTheme::default();
        let style = theme.toggle();

        let mut off_scene = Scene::new(Size::new(200.0, 80.0));
        let off = toggle(&mut off_scene, rect(), false, &style);
        assert!((off.thumb_rect.origin.x - (rect().origin.x + style.thumb_inset)).abs() < 0.01);

        let mut on_scene = Scene::new(Size::new(200.0, 80.0));
        let on = toggle(&mut on_scene, rect(), true, &style);
        assert!(on.thumb_rect.origin.x > off.thumb_rect.origin.x);
    }

    #[test]
    fn track_fill_differs_between_off_and_on() {
        let theme = WgpuTheme::default();
        let style = theme.toggle();
        assert_ne!(style.off_fill, style.on_fill);

        let mut scene = Scene::new(Size::new(200.0, 80.0));
        toggle(&mut scene, rect(), true, &style);
        let on_fill = scene
            .primitives
            .first()
            .and_then(|p| match p {
                Primitive::Quad(q) => Some(q.fill),
                #[cfg(feature = "slug")]
                Primitive::VectorPathWithBorder { fill, .. } => fill.fill_color,
                _ => None,
            })
            .expect("track fill present");
        assert_eq!(on_fill, style.on_fill);
    }

    #[test]
    fn hit_rect_is_expanded_on_every_side_by_hit_padding() {
        let theme = WgpuTheme::default();
        let style = theme.toggle();
        let mut scene = Scene::new(Size::new(200.0, 80.0));
        let regions = toggle(&mut scene, rect(), false, &style);
        assert!((regions.hit_rect.origin.x - (rect().origin.x - style.hit_padding)).abs() < 0.01);
        assert!(regions.hit_rect.size.width > rect().size.width);
    }

    /// Proves the keyboard/gamepad-operability acceptance criterion (#190)
    /// end to end: a key press flips the headless `Toggle`'s state, and this
    /// render function reflects that new state without any logic of its own.
    #[test]
    fn headless_toggle_key_press_drives_the_rendered_thumb_side() {
        let mut headless = HeadlessToggle::new();
        let theme = WgpuTheme::default();
        let style = theme.toggle();

        let mut before_scene = Scene::new(Size::new(200.0, 80.0));
        let before = toggle(&mut before_scene, rect(), headless.is_checked(), &style);

        headless.handle_key_down(" ");
        assert!(headless.is_checked());

        let mut after_scene = Scene::new(Size::new(200.0, 80.0));
        let after = toggle(&mut after_scene, rect(), headless.is_checked(), &style);

        assert!(after.thumb_rect.origin.x > before.thumb_rect.origin.x);
    }

    #[test]
    fn toggle_with_label_omits_text_and_matches_plain_toggle_when_none() {
        let theme = WgpuTheme::default();
        let style = theme.toggle();
        let text_system = BitmapTextSystem::new();

        let mut plain_scene = Scene::new(Size::new(200.0, 80.0));
        let plain = toggle(&mut plain_scene, rect(), true, &style);

        let mut labeled_scene = Scene::new(Size::new(200.0, 80.0));
        let labeled = toggle_with_label(
            &mut labeled_scene,
            rect(),
            true,
            None,
            &style,
            &text_system,
            FontId::BITMAP,
        );

        assert_eq!(plain.hit_rect, labeled.hit_rect);
        assert_eq!(labeled.label_rect, None);
        assert!(!labeled_scene
            .primitives
            .iter()
            .any(|p| matches!(p, Primitive::Text(_))));

        let mut empty_scene = Scene::new(Size::new(200.0, 80.0));
        let empty = toggle_with_label(
            &mut empty_scene,
            rect(),
            true,
            Some(""),
            &style,
            &text_system,
            FontId::BITMAP,
        );
        assert_eq!(plain.hit_rect, empty.hit_rect);
        assert_eq!(empty.label_rect, None);
    }

    #[test]
    fn toggle_with_label_draws_text_right_of_the_track_and_widens_the_hit_rect() {
        let theme = WgpuTheme::default();
        let style = theme.toggle();
        let text_system = BitmapTextSystem::new();

        let mut scene = Scene::new(Size::new(200.0, 80.0));
        let regions = toggle_with_label(
            &mut scene,
            rect(),
            false,
            Some("Wi-Fi"),
            &style,
            &text_system,
            FontId::BITMAP,
        );

        let label_text = scene
            .primitives
            .iter()
            .find_map(|p| match p {
                Primitive::Text(t) if t.content == "Wi-Fi" => Some(t),
                _ => None,
            })
            .expect("label text present");
        let label_rect = regions.label_rect.expect("label_rect populated");
        assert_eq!(label_text.rect, label_rect);
        assert!(label_rect.origin.x >= regions.thumb_rect.width_end());

        assert!(regions.hit_rect.width_end() >= label_rect.width_end());
        let plain_hit_rect = toggle(
            &mut Scene::new(Size::new(200.0, 80.0)),
            rect(),
            false,
            &style,
        )
        .hit_rect;
        assert!(regions.hit_rect.size.width > plain_hit_rect.size.width);
    }
}
