//! `toggle` — the Switch: a pill track and a round thumb, two states.
//!
//! Every metric and colour comes from the measured Switch, resolved against the
//! theme by [`crate::theme::WgpuTheme::toggle_sized`]. The widget draws the
//! track, the thumb and the focus or invalid ring, and returns a
//! [`ToggleRegions`] for hit testing.
//!
//! Keyboard operability (issue #190) is delivered by
//! [`mikui_core::headless::Toggle`]: its `handle_key_down` flips `checked` on
//! `" "` / `"Enter"`. The renderer keeps no component tree between frames and
//! draws whatever the caller holds.
//!
//! With `slug`, the thumb and a whole-pixel track use Card's rounded path; the
//! boxes are the same as without it. What moves between two states is kept by
//! [`crate::transitions`].

use crate::components::BlendSpace;
use crate::tessellation::map_align;
use crate::theme::ToggleStyle;
use crate::types::{Color, CornerRadii, Point, Quad, Rect, Scene, Size, Stroke, TextAlign};
use mikui_style::element::Radius;
use mikui_style::measured::shadcn_nova::switch as measured;
use mikui_text::{FontId, HintingMode, LayoutSpec, TextSystem, VariationSettings};

use super::{
    button::{composite_over, emit_ring},
    label,
    rounded_chrome::{emit_rounded_chrome, emit_whole_pixel_chrome},
};

#[cfg(test)]
#[path = "toggle_measured_tests.rs"]
mod measured_tests;

#[cfg(test)]
#[path = "toggle_chrome_tests.rs"]
mod chrome_tests;

/// Horizontal gap between the track and the label.
pub const TOGGLE_LABEL_GAP_PX: f32 = 6.0;

/// Real glyph-measured width of `text` at `font_size_px`/`line_height_px`,
/// against the same `&dyn TextSystem` + `FontId` the caller's render pass
/// actually paints this label with (#580/#598 review follow-up) — both
/// [`toggle_with_label`]'s own `label_rect` sizing and
/// [`measure`] call this, so neither can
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

/// The regions of a drawn switch. `hit_rect` is what the caller should hit
/// test: the track with the reference's insets, and the label when there is
/// one.
#[derive(Debug, Clone, Copy, PartialEq)]
pub struct ToggleRegions {
    pub track_rect: Rect,
    pub hit_rect: Rect,
    pub thumb_rect: Rect,
    pub label_rect: Option<Rect>,
}

/// What a switch shows, apart from being disabled, which changes its style.
#[derive(Debug, Clone, Copy, Default, PartialEq, Eq)]
pub struct ToggleState {
    pub checked: bool,
    pub invalid: bool,
    /// Focused from the keyboard.
    pub focused: bool,
    /// The thumb starts at the right and travels left.
    pub right_to_left: bool,
}

/// A valid, unfocused switch from left to right.
pub fn toggle(scene: &mut Scene, rect: Rect, checked: bool, style: &ToggleStyle) -> ToggleRegions {
    let state = ToggleState {
        checked,
        ..ToggleState::default()
    };
    toggle_state(scene, rect, state, style)
}

/// Draw the track at `rect`, the thumb inside it and, when invalid or focused,
/// the ring outside it. Nothing is snapped to whole pixels.
pub fn toggle_state(
    scene: &mut Scene,
    rect: Rect,
    state: ToggleState,
    style: &ToggleStyle,
) -> ToggleRegions {
    let on = if state.checked { 1. } else { 0. };
    let ring = state.invalid || state.focused;
    paint(scene, rect, state, style, on, ring)
}

/// As [`toggle_state`], with the thumb the share `on` of its way to the checked
/// place, and the ring asked for on its own: both may be on their way.
pub(crate) fn paint(
    scene: &mut Scene,
    rect: Rect,
    state: ToggleState,
    style: &ToggleStyle,
    on: f32,
    ring: bool,
) -> ToggleRegions {
    let ToggleState {
        checked,
        invalid,
        focused,
        right_to_left,
    } = state;
    let track_radius = corner_radius(measured::ROOT_RADIUS, rect.size.height);
    let border = style.track_stroke_width;
    emit_whole_pixel_chrome(
        scene,
        Quad {
            rect,
            fill: if checked {
                style.on_fill
            } else {
                style.off_fill
            },
            corner_radii: CornerRadii::all(track_radius),
            stroke: Some(Stroke {
                color: if invalid {
                    style.invalid_stroke
                } else if focused {
                    style.focus_stroke
                } else {
                    style.track_stroke
                },
                width: border,
            }),
        },
    );

    // Inside the border and centred across. A checked thumb is at the far edge,
    // where the measured translation takes it, on a track of any width.
    let size = style.thumb_size;
    let translation = measured::thumb_translation(right_to_left, checked);
    let (left, right) = (rect.origin.x + border, rect.width_end() - border - size);
    let (from, to) = if right_to_left {
        (right, left)
    } else {
        (left, right)
    };
    let thumb_x = if on >= 1. {
        to
    } else {
        from + (to - from) * on
    };
    let thumb_rect = Rect::new(
        Point::new(
            thumb_x,
            rect.origin.y
                + (rect.size.height - size) * 0.5
                + translation.y.fraction * size
                + translation.y.px,
        ),
        Size::new(size, size),
    );
    emit_rounded_chrome(
        scene,
        Quad {
            rect: thumb_rect,
            fill: if checked {
                style.on_thumb_fill
            } else {
                style.off_thumb_fill
            },
            corner_radii: CornerRadii::all(corner_radius(measured::THUMB_RADIUS, size)),
            stroke: None,
        },
    );

    if ring {
        let color = if invalid {
            style.invalid_ring
        } else {
            style.focus_ring
        };
        emit_ring(
            scene,
            rect,
            CornerRadii::all(track_radius),
            style.ring_width,
            color,
        );
    }

    ToggleRegions {
        track_rect: rect,
        hit_rect: hit_rect(rect, style),
        thumb_rect,
        label_rect: None,
    }
}

fn corner_radius(radius: Radius, height: f32) -> f32 {
    match radius {
        Radius::Full => height * 0.5,
        Radius::Px(px) => px,
    }
}

fn hit_rect(track: Rect, style: &ToggleStyle) -> Rect {
    let out = style.hit_outset;
    Rect::new(
        Point::new(track.origin.x - out.left, track.origin.y - out.top),
        Size::new(
            track.size.width + out.left + out.right,
            track.size.height + out.top + out.bottom,
        ),
    )
}

/// The measured sizes of a switch node: what layout reserves and what is
/// painted come from the same numbers.
#[derive(Debug, Clone, Copy, PartialEq)]
pub(crate) struct ToggleMetrics {
    pub(crate) track: Size,
    /// Width and line height of a label that is not empty.
    pub(crate) label: Option<Size>,
    gap: f32,
}

impl ToggleMetrics {
    pub(crate) fn new(
        props: &serde_json::Value,
        style: &ToggleStyle,
        text_system: &dyn TextSystem,
        font_id: FontId,
    ) -> Self {
        let length = |name: &str, default| {
            props
                .get(name)
                .and_then(|v| v.as_f64())
                .map_or(default, |v| v as f32)
        };
        let text = props.get("label").and_then(|v| v.as_str()).unwrap_or("");
        let label = (!text.is_empty()).then(|| label_size(text, style, text_system, font_id));
        Self {
            track: Size::new(length("width", style.width), length("height", style.height)),
            label,
            gap: style.label_gap,
        }
    }

    /// The size of the node: the track, and the label after it.
    pub(crate) fn size(&self) -> Size {
        match self.label {
            Some(label) => Size::new(
                self.track.width + self.gap + label.width,
                self.track.height.max(label.height),
            ),
            None => self.track,
        }
    }

    /// The track and the label in a node at `origin`, the track centred across
    /// and the label after it, which is to its left from right to left.
    pub(crate) fn place(&self, origin: Point, right_to_left: bool) -> (Rect, Option<Rect>) {
        let size = self.size();
        let x = if right_to_left {
            origin.x + size.width - self.track.width
        } else {
            origin.x
        };
        let track = Rect::new(
            Point::new(x, origin.y + (size.height - self.track.height) * 0.5),
            self.track,
        );
        let label = self.label.map(|label| {
            let x = if right_to_left {
                track.origin.x - self.gap - label.width
            } else {
                track.width_end() + self.gap
            };
            Rect::new(
                Point::new(x, track.origin.y + (track.size.height - label.height) * 0.5),
                label,
            )
        });
        (track, label)
    }
}

fn label_size(
    text: &str,
    style: &ToggleStyle,
    text_system: &dyn TextSystem,
    font_id: FontId,
) -> Size {
    Size::new(
        measure_label_width(
            text_system,
            font_id,
            style.label_style.font_size_px,
            style.label_style.line_height_px,
            text,
        ),
        style.label_style.line_height_px,
    )
}

/// Paint the label and let a press on it reach the switch.
pub(crate) fn toggle_label(
    scene: &mut Scene,
    regions: ToggleRegions,
    label_rect: Rect,
    text: &str,
    style: &ToggleStyle,
) -> ToggleRegions {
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

/// Same as [`toggle`], plus an optional label painted after the track (#580).
/// Pass `None` or an empty string for the output of [`toggle`].
///
/// When a label is drawn, `hit_rect` covers it too, as a press on the text of
/// `mikui-web`'s `<label>` wrapper toggles the control.
///
/// `text_system`/`font_id` are the pair the caller's render pass paints the
/// label with, so that its box fits the real glyph widths (#580/#598).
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

    let size = label_size(text, style, text_system, font_id);
    let label_rect = Rect::new(
        Point::new(
            rect.width_end() + style.label_gap,
            rect.origin.y + (rect.size.height - size.height) * 0.5,
        ),
        size,
    );
    toggle_label(scene, regions, label_rect, text, style)
}

impl ToggleStyle {
    /// The colours to give the painter for a switch over `backdrop`.
    ///
    /// CSS blends in encoded sRGB, so a linear target needs another alpha for
    /// the track and the ring. One alpha is exact only for greys: a tinted
    /// colour is given as the colour CSS shows. So is a translucent border,
    /// which the shader mixes with the fill in linear light on every target.
    /// Under a translucent backdrop the real pixel is unknown and nothing
    /// changes.
    pub(crate) fn painted(self, checked: bool, backdrop: Color, space: BlendSpace) -> Self {
        if backdrop.a < 1.0 {
            return self;
        }
        let under = composite_over(
            if checked { self.on_fill } else { self.off_fill },
            backdrop,
            BlendSpace::SrgbDirect,
        );
        let over_track = |color: Color| {
            if color.a > 0.0 && color.a < 1.0 {
                composite_over(color, under, BlendSpace::SrgbDirect)
            } else {
                color
            }
        };
        let grey = |c: Color| c.r == c.g && c.g == c.b;
        let fill = |color: Color| {
            if space == BlendSpace::Linear && !(grey(color) && grey(backdrop)) && color.a < 1.0 {
                composite_over(color, backdrop, BlendSpace::SrgbDirect)
            } else {
                crate::theme::css_neutral_fill(color, backdrop, space)
            }
        };
        Self {
            off_fill: fill(self.off_fill),
            on_fill: fill(self.on_fill),
            focus_ring: fill(self.focus_ring),
            invalid_ring: fill(self.invalid_ring),
            track_stroke: over_track(self.track_stroke),
            focus_stroke: over_track(self.focus_stroke),
            invalid_stroke: over_track(self.invalid_stroke),
            off_thumb_fill: over_track(self.off_thumb_fill),
            on_thumb_fill: over_track(self.on_thumb_fill),
            ..self
        }
    }

    /// The disabled look for a target without layers: each colour as CSS shows
    /// it under the group opacity, so that the track does not show through the
    /// thumb.
    pub(crate) fn dimmed(self, checked: bool, backdrop: Color) -> Self {
        let over = |color, under| composite_over(color, under, BlendSpace::SrgbDirect);
        let dim = |color: Color, under| {
            if color.a <= 0.0 {
                return color;
            }
            over(
                over(color, under).multiply_alpha(self.disabled_opacity),
                backdrop,
            )
        };
        let under = over(if checked { self.on_fill } else { self.off_fill }, backdrop);
        Self {
            off_fill: dim(self.off_fill, backdrop),
            on_fill: dim(self.on_fill, backdrop),
            focus_ring: dim(self.focus_ring, backdrop),
            invalid_ring: dim(self.invalid_ring, backdrop),
            track_stroke: dim(self.track_stroke, under),
            focus_stroke: dim(self.focus_stroke, under),
            invalid_stroke: dim(self.invalid_stroke, under),
            off_thumb_fill: dim(self.off_thumb_fill, under),
            on_thumb_fill: dim(self.on_thumb_fill, under),
            ..self
        }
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
        assert_eq!(
            off.thumb_rect.origin.x,
            rect().origin.x + style.track_stroke_width
        );

        let mut on_scene = Scene::new(Size::new(200.0, 80.0));
        let on = toggle(&mut on_scene, rect(), true, &style);
        assert!(on.thumb_rect.origin.x > off.thumb_rect.origin.x);
    }

    #[test]
    fn a_checked_thumb_reaches_the_end_of_any_track() {
        let theme = WgpuTheme::default();
        for (width, size) in [(32.0, 16.0), (24.0, 12.0), (60.0, 16.0), (32.0, 10.0)] {
            let mut style = theme.toggle();
            style.thumb_size = size;
            let track = Rect::new(Point::new(10.0, 10.0), Size::new(width, 20.0));
            for right_to_left in [false, true] {
                for checked in [false, true] {
                    let state = ToggleState {
                        checked,
                        right_to_left,
                        ..ToggleState::default()
                    };
                    let mut scene = Scene::new(Size::new(200.0, 80.0));
                    let thumb = toggle_state(&mut scene, track, state, &style).thumb_rect;
                    let border = style.track_stroke_width;
                    let (near, far) = (10.0 + border, 10.0 + width - border - size);
                    let expected = if checked != right_to_left { far } else { near };
                    let at = (width, size, right_to_left, checked);
                    assert!(
                        (thumb.origin.x - expected).abs() < 1e-4,
                        "{at:?}: {thumb:?}"
                    );
                }
            }
        }
    }

    /// The measured translation, a share of the thumb, ends there as well.
    #[test]
    fn the_measured_translation_ends_at_the_far_edge() {
        use measured::Size as Measured;
        let border = measured::ROOT_BORDER_WIDTH;
        for size in [Measured::Default, Measured::Sm] {
            let (width, thumb) = (measured::root_width(size), measured::thumb_width(size));
            let travel = width - 2.0 * border - thumb;
            for (right_to_left, direction) in [(false, 1.0), (true, -1.0)] {
                for (checked, share) in [(false, 0.0), (true, 1.0)] {
                    let x = measured::thumb_translation(right_to_left, checked).x;
                    assert!((x.fraction * thumb + x.px - direction * share * travel).abs() < 1e-4);
                }
            }
        }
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
                #[cfg(feature = "slug")]
                Primitive::VectorPath(path) => path.fill_color,
                _ => None,
            })
            .expect("track fill present");
        assert_eq!(on_fill, style.on_fill);
    }

    #[test]
    fn hit_rect_is_expanded_on_every_side_by_the_outset() {
        let style = WgpuTheme::default().toggle();
        let mut scene = Scene::new(Size::new(200.0, 80.0));
        let regions = toggle(&mut scene, rect(), false, &style);
        assert_eq!(regions.hit_rect, hit_rect(rect(), &style));
        let out = style.hit_outset;
        assert!([out.left, out.top, out.right, out.bottom]
            .iter()
            .all(|side| *side > 0.0));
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
