//! `slider` — horizontal track + filled portion + circular thumb.
//!
//! `fraction` is clamped to `[0.0, 1.0]`. The caller supplies the outer
//! `track_rect`; the widget draws everything and returns a [`SliderRegions`]
//! so the caller can hit-test (the vertically expanded `hit_rect`) and assert
//! on the thumb position in tests.
//!
//! [`slider_with_label`] extends this with an optional value label and is
//! the entry point for issue #190's "shows its current value as a label
//! while dragging". The stepped/keyboard-adjustable half of #190 is
//! [`mikui_core::headless::Slider`] — logic-only and identical across every
//! backend; this module only ever renders the `fraction` the caller hands
//! it each frame.

use crate::theme::SliderStyle;
use crate::types::{
    CornerRadii, Point, Quad, Rect, Scene, Size, Stroke, Text, TextAlign, TextStyle,
};

use super::rounded_chrome::emit_rounded_chrome;

/// Default track width `bridge::builtins::SliderRenderer` and
/// `walker::measure_custom`'s `"slider"` arm both fall back to when the
/// node carries no explicit `width` prop — an arbitrary but shared
/// constant (#580/#598), the same "reserve what the renderer will
/// actually paint" contract `SEGMENTED_SELECT_SEGMENT_WIDTH_PX` already
/// follows.
pub const DEFAULT_WIDTH_PX: f32 = 200.0;
/// Overall box height with the shipped theme's hit padding on both sides.
pub const DEFAULT_HEIGHT_PX: f32 = 24.0;
/// Height of the painted track, excluding the thumb and hit padding.
pub const DEFAULT_TRACK_HEIGHT_PX: f32 = 8.0;

/// Return value of [`slider`]. `hit_rect` is the rect the caller should push
/// into their `PanelLayout<T>` (expanded vertically for easier grabbing);
/// `thumb_rect` is useful for tests and debugging.
#[derive(Debug, Clone, Copy, PartialEq)]
pub struct SliderRegions {
    pub track_rect: Rect,
    pub hit_rect: Rect,
    pub thumb_rect: Rect,
}

/// Horizontal slider — track with a filled portion + a circular thumb.
///
/// `fraction` is clamped to `[0.0, 1.0]`. The caller supplies the outer
/// `track_rect`; the widget draws everything and returns the regions to
/// hit-test.
/// Rounded track, fill, and thumb chrome use Slug when supported. Each
/// shape can fall back to its authored Quad independently.
pub fn slider(
    scene: &mut Scene,
    track_rect: Rect,
    fraction: f32,
    style: &SliderStyle,
) -> SliderRegions {
    paint_slider(scene, track_rect, track_rect, fraction, style)
}

/// Track, thumb travel and thumb diameter for the retained control.
/// Reserve halo space before positioning the thumb, so focus never moves
/// the value or paints into a neighbour. Scale down for tiny allocations.
pub(crate) fn retained_geometry(bounds: Rect, diameter: f32) -> (Rect, Rect, f32) {
    let width = bounds.size.width;
    let height = bounds.size.height;
    let halo = super::button::FOCUS_RING_HALO_WIDTH_PX.min(width.min(height) * 0.25);
    let track_height = 6.0_f32.min(height);
    let track = Rect::new(
        Point::new(
            bounds.origin.x + halo,
            bounds.origin.y + (height - track_height) * 0.5,
        ),
        Size::new(width - 2.0 * halo, track_height),
    );
    let diameter = diameter
        .min(height - 2.0 * halo)
        .min(track.size.width * 0.5);
    let travel = Rect::new(
        Point::new(track.origin.x + diameter * 0.5, track.origin.y),
        Size::new(track.size.width - diameter, track_height),
    );
    (track, travel, diameter)
}

/// Retained controls inset the thumb's travel within the track. Immediate
/// mode hosts supply their own track and keep the original edge centers.
pub(crate) fn paint_slider(
    scene: &mut Scene,
    track_rect: Rect,
    travel: Rect,
    fraction: f32,
    style: &SliderStyle,
) -> SliderRegions {
    let fraction = fraction.clamp(0.0, 1.0);

    emit_slider_chrome(
        scene,
        Quad {
            rect: track_rect,
            fill: style.track_fill,
            corner_radii: CornerRadii::all(style.track_corner_radius),
            stroke: Some(Stroke {
                color: style.track_stroke,
                width: style.track_stroke_width,
            }),
        },
    );
    let filled_rect = Rect::new(
        track_rect.origin,
        Size::new(track_rect.size.width * fraction, track_rect.size.height),
    );
    emit_slider_chrome(
        scene,
        Quad {
            rect: filled_rect,
            fill: style.filled_fill,
            corner_radii: CornerRadii::all(style.track_corner_radius),
            stroke: None,
        },
    );
    let thumb_center_x = travel.origin.x + travel.size.width * fraction;
    let thumb_rect = Rect::new(
        Point::new(
            thumb_center_x - style.thumb_diameter * 0.5,
            track_rect.origin.y + (track_rect.size.height - style.thumb_diameter) * 0.5,
        ),
        Size::new(style.thumb_diameter, style.thumb_diameter),
    );
    emit_slider_chrome(
        scene,
        Quad {
            rect: thumb_rect,
            fill: style.thumb_fill,
            corner_radii: CornerRadii::all(style.thumb_diameter * 0.5),
            stroke: Some(Stroke {
                color: style.thumb_stroke,
                width: 1.0,
            }),
        },
    );

    // Keep the padded track target large enough for the painted thumb.
    let hit_padding = style
        .hit_padding
        .max((thumb_rect.size.height - track_rect.size.height) * 0.5);
    let hit_rect = Rect::new(
        Point::new(track_rect.origin.x, track_rect.origin.y - hit_padding),
        Size::new(
            track_rect.size.width,
            track_rect.size.height + hit_padding * 2.0,
        ),
    );

    SliderRegions {
        track_rect,
        hit_rect,
        thumb_rect,
    }
}

fn emit_slider_chrome(scene: &mut Scene, quad: Quad) {
    #[cfg(feature = "slug")]
    {
        let rect = quad.rect;
        let radius = quad.corner_radii.top_left;
        if ![
            rect.origin.x,
            rect.origin.y,
            rect.width_end(),
            rect.height_end(),
        ]
        .into_iter()
        .all(f32::is_finite)
        {
            return;
        }
        // Keep finite subpixel slivers and degenerate bounds in the legacy lane.
        // An unbordered square fill also needs the Quad's hard edges.
        if rect.size.width < 1.0
            || rect.size.height < 1.0
            || !radius.is_finite()
            || (quad.stroke.is_none() && radius <= 0.0)
            || quad.stroke.is_some_and(|stroke| !stroke.width.is_finite())
        {
            scene.quad(quad);
            return;
        }
    }
    emit_rounded_chrome(scene, quad);
}

/// Invert [`slider`]'s own `fraction -> thumb_center_x` mapping
/// (`track_rect.origin.x + track_rect.size.width * fraction`) back to a
/// fraction, given a cursor x position — the pure geometry
/// `WgpuApp::begin_slider_drag`/`update_slider_drag` and
/// `pointer::dispatch_custom_click`'s `"slider"` arm both need to turn a
/// click/drag position into the value to write back. Lives next to
/// [`slider`] itself (not in `app.rs`/`pointer.rs`) so the paint-time
/// mapping and the hit-time inverse of it can never drift apart the way
/// #513 kept finding for the scroll thumb's own paint-vs-hit geometry.
///
/// Takes either `track_rect` or [`SliderRegions::hit_rect`] — both share
/// the same `origin.x`/`size.width`, only the vertical extent differs — so
/// a caller holding either can call this directly. Clamped to `[0.0,
/// 1.0]`; a zero-width rect returns `0.0` rather than dividing by zero.
pub fn fraction_at(rect: Rect, cursor_x: f32) -> f32 {
    if rect.size.width <= 0.0 {
        return 0.0;
    }
    ((cursor_x - rect.origin.x) / rect.size.width).clamp(0.0, 1.0)
}

/// Same as [`slider`], plus an optional value label centered above the
/// thumb (issue #190's "shows its current value as a label while
/// dragging"). `value_label` is caller-formatted (e.g. `"50%"`, `"1.20 m"`)
/// — this widget stays unit-agnostic, matching every other label-taking
/// widget in this module (`text_field`, `label`, …).
///
/// `slider` itself is unchanged for existing call sites (e.g.
/// [`crate::builder::UiBuilder::number_row`]); pass `None` here to recover
/// identical output to calling [`slider`] directly. The caller decides when
/// to pass `Some` — typically while the drag that moves this slider is in
/// progress — since this immediate-mode widget has no notion of time or
/// input state of its own.
pub fn slider_with_label(
    scene: &mut Scene,
    track_rect: Rect,
    fraction: f32,
    value_label: Option<&str>,
    style: &SliderStyle,
) -> SliderRegions {
    let regions = slider(scene, track_rect, fraction, style);

    if let Some(text) = value_label {
        let label_style = style.value_label_style;
        let label_height = label_style.line_height_px;
        // Approximate width, consistent with `text_field`'s per-char-count
        // approximation pending real glyph measurement (#182).
        let label_width = (text.chars().count() as f32 * label_style.font_size_px * 0.6).max(24.0);
        let thumb_center_x = regions.thumb_rect.origin.x + regions.thumb_rect.size.width * 0.5;
        let label_rect = Rect::new(
            Point::new(
                thumb_center_x - label_width * 0.5,
                regions.thumb_rect.origin.y - label_height - style.value_label_gap,
            ),
            Size::new(label_width, label_height),
        );
        scene.text(Text {
            rect: label_rect,
            content: text.to_string(),
            style: TextStyle {
                align: TextAlign::Center,
                ..label_style
            },
        });
    }

    regions
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::theme::WgpuTheme;
    use crate::types::{Primitive, Size};

    #[test]
    fn slider_label_uses_custom_font_metrics_and_thumb_gap() {
        let mut scene = Scene::new(Size::new(400.0, 100.0));
        let mut theme = WgpuTheme::default();
        theme.tokens.spacing.slider_value_label = crate::theme::FontMetrics {
            font_size_px: 17.0,
            line_height_px: 24.0,
        };
        theme.tokens.spacing.slider_value_label_gap = 9.0;
        let track = Rect::new(Point::new(10.0, 52.0), Size::new(200.0, 8.0));
        let regions = slider_with_label(&mut scene, track, 0.5, Some("50%"), &theme.slider());
        let Some(Primitive::Text(label)) = scene.primitives.last() else {
            panic!("expected a slider label");
        };
        assert_eq!(label.style.font_size_px, 17.0);
        assert_eq!(label.rect.size.height, 24.0);
        assert_eq!(
            label.rect.origin.y + label.rect.size.height,
            regions.thumb_rect.origin.y - 9.0
        );
    }

    #[test]
    fn slider_thumb_sits_proportional_to_fraction() {
        let mut scene = Scene::new(Size::new(400.0, 80.0));
        let theme = WgpuTheme::default();
        let style = theme.slider();
        let track = Rect::new(Point::new(10.0, 40.0), Size::new(200.0, 8.0));
        let regions = slider(&mut scene, track, 0.25, &style);
        let thumb_center = regions.thumb_rect.origin.x + regions.thumb_rect.size.width * 0.5;
        let expected = track.origin.x + track.size.width * 0.25;
        assert!((thumb_center - expected).abs() < 0.5);
    }

    /// `fraction_at` must invert `slider`'s own thumb-center mapping
    /// exactly, at the min/mid/max of the range — the round-trip
    /// `begin_slider_drag`/`update_slider_drag` depend on to land a drag
    /// release back at the same fraction the thumb was painted at.
    #[test]
    fn fraction_at_inverts_the_thumb_center_mapping_at_min_mid_and_max() {
        let mut scene = Scene::new(Size::new(400.0, 80.0));
        let theme = WgpuTheme::default();
        let style = theme.slider();
        let track = Rect::new(Point::new(10.0, 40.0), Size::new(200.0, 8.0));
        for fraction in [0.0, 0.5, 1.0] {
            let regions = slider(&mut scene, track, fraction, &style);
            let thumb_center_x = regions.thumb_rect.origin.x + regions.thumb_rect.size.width * 0.5;
            let recovered = fraction_at(track, thumb_center_x);
            assert!(
                (recovered - fraction).abs() < 0.01,
                "fraction {fraction} round-tripped to {recovered}"
            );
        }
    }

    #[test]
    fn fraction_at_clamps_outside_the_track_and_never_panics_on_zero_width() {
        let track = Rect::new(Point::new(10.0, 40.0), Size::new(200.0, 8.0));
        assert_eq!(fraction_at(track, -100.0), 0.0);
        assert_eq!(fraction_at(track, 1000.0), 1.0);

        let zero_width = Rect::new(Point::new(10.0, 40.0), Size::new(0.0, 8.0));
        assert_eq!(fraction_at(zero_width, 50.0), 0.0);
    }

    fn track() -> Rect {
        Rect::new(Point::new(10.0, 40.0), Size::new(200.0, 8.0))
    }

    #[test]
    fn slider_with_label_omits_text_when_none() {
        let mut scene = Scene::new(Size::new(400.0, 80.0));
        let theme = WgpuTheme::default();
        slider_with_label(&mut scene, track(), 0.5, None, &theme.slider());
        assert!(!scene
            .primitives
            .iter()
            .any(|p| matches!(p, Primitive::Text(_))));
    }

    #[test]
    fn slider_with_label_draws_value_centered_over_thumb() {
        let mut scene = Scene::new(Size::new(400.0, 80.0));
        let theme = WgpuTheme::default();
        let regions = slider_with_label(&mut scene, track(), 0.5, Some("50%"), &theme.slider());
        let label = scene
            .primitives
            .iter()
            .find_map(|p| match p {
                Primitive::Text(t) if t.content == "50%" => Some(t),
                _ => None,
            })
            .expect("value label text present");
        let label_center_x = label.rect.origin.x + label.rect.size.width * 0.5;
        let thumb_center_x = regions.thumb_rect.origin.x + regions.thumb_rect.size.width * 0.5;
        assert!((label_center_x - thumb_center_x).abs() < 0.5);
    }

    /// Proves the keyboard/gamepad-operability + stepped-mode acceptance
    /// criterion (#190) end to end: repeated `ArrowRight` presses drive the
    /// headless `Slider`'s fraction, and this render function reflects that
    /// new fraction without any logic of its own.
    #[test]
    fn headless_slider_arrow_key_steps_drive_the_rendered_thumb_position() {
        use mikui_core::headless::{KeyboardInteractable, Slider as HeadlessSlider};

        let mut headless = HeadlessSlider::builder()
            .min(0.0)
            .max(1.0)
            .step(0.1)
            .value(0.0)
            .build();
        for _ in 0..5 {
            headless.handle_key_down("ArrowRight");
        }
        assert!((headless.fraction() - 0.5).abs() < f32::EPSILON);

        let mut scene = Scene::new(Size::new(400.0, 80.0));
        let theme = WgpuTheme::default();
        let regions = slider(&mut scene, track(), headless.fraction(), &theme.slider());
        let thumb_center = regions.thumb_rect.origin.x + regions.thumb_rect.size.width * 0.5;
        let expected = track().origin.x + track().size.width * 0.5;
        assert!((thumb_center - expected).abs() < 0.5);
    }
}
