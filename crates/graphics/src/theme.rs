//! Backend theme tokens and variant resolvers for mikui-graphics.
//! `WgpuTheme` maps semantic tokens and shadcn-style variants into concrete
//! colors, typography, spacing, and component chrome.
//!
//! The shape follows [shadcn/ui] and [`miklabs/ui`] conventions: widgets take
//! a `variant` and a `size`, and the theme resolves the pair to a concrete
//! `ButtonStyle` / `SliderStyle` / etc. That keeps widget call sites
//! declarative (`button(..., ButtonVariant::Outline, ButtonSize::Sm, ...)`)
//! while all color tokens live in one place.
//!
//! State (`ButtonState::Idle` / `ButtonState::Active`) is orthogonal to
//! variant — it represents whether the widget is currently picked / selected
//! / toggled on, and is supplied by the caller each frame.
//!
//! [shadcn/ui]: https://ui.shadcn.com/
//! [`miklabs/ui`]: https://github.com/mikbry/ui

use crate::components::BlendSpace;
use crate::types::FontFaceId;
use crate::types::{
    linear_alpha_for_srgb_blend, Color, FontWeight, Insets, Stroke, TextAlign, TextStyle,
};
use mikui_core::components::SwitchSize;
use mikui_style::{ColorTokens, Oklch};

/// CSS `color-mix(in oklch, from, to amount)`.
fn mix_oklch(from: Color, to: Color, amount: f32) -> Color {
    use mikui_color::Srgb;

    let oklch = |c: Color| Oklch::from_srgb(Srgb::new(c.r, c.g, c.b, c.a));
    let (a, b) = (oklch(from), oklch(to));
    let (wa, wb) = ((1.0 - amount) * a.alpha, amount * b.alpha);
    let alpha = wa + wb;
    if alpha == 0.0 {
        return Color::from_srgb(0.0, 0.0, 0.0).multiply_alpha(0.0);
    }
    // A colour without chroma has no hue of its own.
    let hue = match (a.c == 0.0, b.c == 0.0) {
        (true, _) => b.h,
        (_, true) => a.h,
        // The shorter way round.
        _ => a.h + ((b.h - a.h + 180.0).rem_euclid(360.0) - 180.0) * amount,
    };
    let mixed = Oklch::with_alpha(
        (a.l * wa + b.l * wb) / alpha,
        (a.c * wa + b.c * wb) / alpha,
        hue,
        alpha,
    )
    .to_srgb();
    Color::from_srgb(mixed.r, mixed.g, mixed.b).multiply_alpha(mixed.a)
}

/// Resolve a recipe color against the active Graphics token overrides.
pub(crate) fn recipe_color(paint: mikui_style::recipe::Color, tokens: &ThemeTokens) -> Color {
    use mikui_style::recipe::{Color as Paint, Token};

    let token = |role| match role {
        Token::Background => tokens.surface,
        Token::Foreground | Token::CardForeground => tokens.surface_foreground,
        Token::Card => tokens.card_fill,
        Token::Primary => tokens.primary,
        Token::PrimaryForeground => tokens.primary_foreground,
        Token::Secondary => tokens.secondary,
        Token::SecondaryForeground => tokens.secondary_foreground,
        Token::Muted => tokens.muted,
        Token::MutedForeground => tokens.muted_foreground,
        Token::Border => tokens.border,
        Token::Input => tokens.input,
        Token::Destructive => tokens.destructive,
        Token::Ring => tokens.primary_ring,
        Token::Accent => tokens.accent,
        Token::AccentForeground => tokens.accent_foreground,
        Token::Popover => tokens
            .popover_colors
            .map_or(tokens.card_fill, |pair| pair.0),
        Token::PopoverForeground => tokens
            .popover_colors
            .map_or(tokens.surface_foreground, |pair| pair.1),
    };
    match paint {
        Paint::Transparent => Color::TRANSPARENT,
        Paint::Token(role) => token(role),
        Paint::Tint(role, alpha) => token(role).multiply_alpha(alpha),
        Paint::Mix(base, other, amount) => mix_oklch(token(base), token(other), amount),
        Paint::Srgb([r, g, b]) => Color::from_srgb(
            f32::from(r) / 255.0,
            f32::from(g) / 255.0,
            f32::from(b) / 255.0,
        ),
        Paint::Srgba([r, g, b], alpha) => Color::from_srgb(
            f32::from(r) / 255.0,
            f32::from(g) / 255.0,
            f32::from(b) / 255.0,
        )
        .multiply_alpha(alpha),
    }
}

/// A deliberate CSS fill match, resolved for its actual target/backdrop.
/// Used by the built-in neutral CSS fills (#452), not arbitrary authored
/// materials. Custom chromatic colors retain the helper's approximation.
pub(crate) fn css_neutral_fill(fill: Color, backdrop: Color, space: BlendSpace) -> Color {
    match space {
        BlendSpace::Linear => fill.with_alpha(linear_alpha_for_srgb_blend(fill, backdrop, fill.a)),
        BlendSpace::SrgbDirect => fill,
    }
}

/// A translucent stroke (a CSS border) resolved for its actual target. CSS
/// paints a border over the element's own background, so the backdrop the
/// alpha is solved against is `fill` composited over `backdrop` in sRGB, the
/// way a browser does (#1240). A `BlendSpace::SrgbDirect` target keeps the CSS
/// alpha; an opaque stroke is unchanged on either target.
///
/// The solve assumes what sits under the border is opaque. When `fill` over
/// `backdrop` is not (a transparent window clears to alpha 0 and shows the
/// desktop or a blur through), the real pixel under the border is unknown,
/// and solving against the composite's colour alone would thin a 10% border
/// to about 1%; the stroke keeps the token alpha instead.
pub(crate) fn stroke_for_blend_space(
    stroke: Color,
    fill: Color,
    backdrop: Color,
    space: BlendSpace,
) -> Color {
    let under = fill.a + backdrop.a * (1.0 - fill.a);
    if under < 1.0 - 1.0 / 512.0 {
        return stroke;
    }
    css_neutral_fill(stroke, srgb_over(fill, backdrop), space)
}

/// A translucent text colour for a painter that knows what lies behind it. The
/// glyph shader blends text as CSS does over the page it assumes from the
/// colour; this is the alpha that gives CSS's pixel over `backdrop` instead.
/// Without that shader text is blended as any other fill.
pub(crate) fn text_for_backdrop(text: Color, backdrop: Color, space: BlendSpace) -> Color {
    if space == BlendSpace::SrgbDirect || text.a >= 1.0 || backdrop.a < 1.0 {
        return text;
    }
    text_shown_at(
        text,
        linear_alpha_for_srgb_blend(text, backdrop, text.a),
        space,
    )
}

/// The alpha a target blends `text` with where a glyph covers a pixel whole.
pub(crate) fn text_alpha_shown(text: Color, space: BlendSpace) -> f32 {
    if space == BlendSpace::SrgbDirect || cfg!(not(feature = "slug")) {
        return text.a;
    }
    let rgb = [text.r, text.g, text.b].map(mikui_color::srgb_to_linear);
    mikui_color::text_coverage_for_linear_blend(text.a, rgb)
}

/// `text` with the alpha whose [`text_alpha_shown`] is `wanted`.
pub(crate) fn text_shown_at(text: Color, wanted: f32, space: BlendSpace) -> Color {
    if space == BlendSpace::SrgbDirect || cfg!(not(feature = "slug")) {
        return text.with_alpha(wanted);
    }
    if wanted <= 0.0 || wanted >= 1.0 {
        return text.with_alpha(wanted.clamp(0.0, 1.0));
    }
    // The curve rises with the alpha, so halving finds the one that gives it.
    let (mut low, mut high) = (0.0_f32, 1.0_f32);
    for _ in 0..24 {
        let middle = (low + high) / 2.0;
        if text_alpha_shown(text.with_alpha(middle), space) < wanted {
            low = middle;
        } else {
            high = middle;
        }
    }
    text.with_alpha((low + high) / 2.0)
}

/// Resolves the translucent `border`/`card_border` tokens on the primitives a
/// component painter pushed since `from` (#1240), for painters that take only
/// a theme and so cannot resolve their own chrome against a blend space. A
/// stroke is solved against its own quad's fill over `backdrop`; a divider
/// fill (a quad or path filled with the token) is solved against `backdrop`
/// alone. The range is the painter's own output, so no other primitive is
/// touched. A no-op on `SrgbDirect` and for opaque tokens (light theme).
pub(crate) fn resolve_border_tokens(
    scene: &mut crate::types::Scene,
    from: usize,
    theme: &WgpuTheme,
    backdrop: Color,
    space: BlendSpace,
) {
    let tokens = [theme.tokens.border, theme.tokens.card_border];
    if space == BlendSpace::SrgbDirect || tokens.iter().all(|t| t.a >= 1.0) {
        return;
    }
    let is_token = |c: Color| tokens.contains(&c);
    let solve = |c: Color, fill: Color| stroke_for_blend_space(c, fill, backdrop, space);
    for primitive in scene.primitives.iter_mut().skip(from) {
        match primitive {
            crate::types::Primitive::Quad(q) => {
                let fill = q.fill;
                if let Some(stroke) = q.stroke.as_mut().filter(|s| is_token(s.color)) {
                    stroke.color = solve(stroke.color, fill);
                } else if q.stroke.is_none() && is_token(q.fill) {
                    q.fill = solve(q.fill, Color::TRANSPARENT);
                }
            }
            #[cfg(feature = "slug")]
            crate::types::Primitive::VectorPathWithBorder {
                fill, border_color, ..
            } if is_token(*border_color) => {
                let under = fill.fill_color.unwrap_or(Color::TRANSPARENT);
                *border_color = solve(*border_color, under);
            }
            #[cfg(feature = "slug")]
            crate::types::Primitive::VectorPath(path) => {
                let fill = path.fill_color.unwrap_or(Color::TRANSPARENT);
                if path.stroke.is_some() && is_token(path.stroke_color) {
                    path.stroke_color = solve(path.stroke_color, fill);
                }
                if path.stroke.is_none() && path.fill_color.is_some_and(is_token) {
                    path.fill_color = Some(solve(fill, Color::TRANSPARENT));
                }
            }
            _ => {}
        }
    }
}

/// [`resolve_border_tokens`] for chrome `WgpuApp` paints after the walk
/// (menus, the combobox popup, toasts), with no walk context in scope. Only
/// `WgpuApp` paints these, and it always renders in `BlendSpace::Linear` (its
/// `WalkOptions::blend_space`), so that space is real here, not a guess;
/// `backdrop` is the app's own walk root (`WgpuApp::chrome_backdrop`) (#1240).
/// Gated on `native_shell` like its only callers: a build without the
/// retained shell (an embedder such as `host-embed-bevy`) has none.
#[cfg(any(native_shell, test))]
pub(crate) fn resolve_border_tokens_native(
    scene: &mut crate::types::Scene,
    from: usize,
    theme: &WgpuTheme,
    backdrop: Color,
) {
    resolve_border_tokens(scene, from, theme, backdrop, BlendSpace::Linear);
}

/// `fg` over `bg` blended directly on the sRGB-encoded channels at `fg.a`,
/// returned opaque: the CSS composite. See [`mikui_color::srgb_over`].
pub(crate) fn srgb_over(fg: Color, bg: Color) -> Color {
    mikui_color::srgb_over(fg.into(), bg.into()).into()
}

/// Converts a [`mikui_style::Oklch`] catalog value into this renderer's own
/// sRGB-perceptual [`Color`] via [`mikui_color::Oklch::to_srgb`]. `oklch.alpha`
/// passes straight through, so a caller that needs a different alpha than the
/// catalog's own (`ThemeTokens`'s several backend-specific alpha corrections,
/// documented at each such field below) applies it with [`Color::with_alpha`]
/// after calling this.
fn oklch_to_color(oklch: Oklch) -> Color {
    oklch.to_srgb().into()
}

#[cfg(test)]
#[path = "button_paint_tests.rs"]
pub(crate) mod button_paint_tests;

#[cfg(test)]
mod oklch_to_color_tests {
    //! Anchors `oklch_to_color` against the exact hand-converted literals
    //! this module's pre-#549 `WgpuTheme::default()`/`examples/shadcn-parity`
    //! history already shipped (each one's own doc comment names the source
    //! `oklch(...)` value) — proves the new runtime conversion reproduces
    //! them to within 8-bit rounding instead of silently drifting.

    /// The `0.002` f32 tolerance in `mikui-color`'s oklch anchor tests isn't tight
    /// enough to prove `WgpuTheme::dark()` renders *byte-identical*
    /// pixels to pre-#549's hand-literal `Default` impl — a GPU readback
    /// (what `card_shadow_vector_gpu.rs`'s Lavapipe-only tests compare)
    /// quantizes every channel to `u8` first, and `0.002` of f32 error
    /// can straddle that rounding boundary. Quantizes both sides the same
    /// way a readback would and asserts the bytes tie exactly, for every
    /// `oklch_to_color`-derived `ThemeTokens` field `dark()` carries over
    /// from the old literal `Default` impl verbatim.
    fn to_byte(c: f32) -> u8 {
        (c.clamp(0.0, 1.0) * 255.0).round() as u8
    }

    #[test]
    fn dark_theme_oklch_fields_are_byte_identical_to_the_old_hand_literals() {
        use crate::theme::WgpuTheme;

        let dark = WgpuTheme::dark();
        let t = dark.tokens;
        // (field, old hand literal) — every field `dark()` now computes via
        // `oklch_to_color` instead of writing out by hand, pre-#549.
        let cases: &[(&str, crate::types::Color, crate::types::Color)] = &[
            (
                "primary",
                t.primary,
                crate::types::Color::rgba(0.898, 0.898, 0.898, 1.0),
            ),
            (
                "primary_foreground",
                t.primary_foreground,
                crate::types::Color::rgba(0.0905, 0.0905, 0.0905, 1.0),
            ),
            (
                "primary_ring",
                t.primary_ring,
                crate::types::Color::rgba(0.4515, 0.4515, 0.4515, 1.0),
            ),
            (
                "muted",
                t.muted,
                crate::types::Color::rgba(0.1494, 0.1494, 0.1494, 1.0),
            ),
            (
                "muted_foreground",
                t.muted_foreground,
                crate::types::Color::rgba(0.6302, 0.6302, 0.6302, 1.0),
            ),
            (
                "surface",
                t.surface,
                crate::types::Color::rgba(0.0394, 0.0394, 0.0394, 0.9),
            ),
            (
                "surface_foreground",
                t.surface_foreground,
                crate::types::Color::rgba(0.9803, 0.9803, 0.9803, 1.0),
            ),
            (
                "border",
                t.border,
                crate::types::Color::rgba(1.0, 1.0, 1.0, 0.10),
            ),
            (
                "destructive",
                t.destructive,
                crate::types::Color::rgba(1.0, 0.3912, 0.4039, 1.0),
            ),
            (
                "secondary",
                t.secondary,
                crate::types::Color::rgba(0.1494, 0.1494, 0.1494, 0.96),
            ),
            (
                "secondary_foreground",
                t.secondary_foreground,
                crate::types::Color::rgba(0.9803, 0.9803, 0.9803, 1.0),
            ),
            (
                "accent",
                t.accent,
                crate::types::Color::rgba(0.1494, 0.1494, 0.1494, 0.96),
            ),
            (
                "accent_foreground",
                t.accent_foreground,
                crate::types::Color::rgba(0.9803, 0.9803, 0.9803, 1.0),
            ),
            (
                "card_fill",
                t.card_fill,
                crate::types::Color::rgba(0.0905, 0.0905, 0.0905, 0.92),
            ),
            (
                "body_foreground",
                t.body_foreground,
                crate::types::Color::rgba(0.9803, 0.9803, 0.9803, 1.0),
            ),
            (
                "input",
                t.input,
                crate::types::Color::rgba(1.0, 1.0, 1.0, 0.15),
            ),
        ];
        for (name, actual, expected) in cases {
            let actual_bytes = [
                to_byte(actual.r),
                to_byte(actual.g),
                to_byte(actual.b),
                to_byte(actual.a),
            ];
            let expected_bytes = [
                to_byte(expected.r),
                to_byte(expected.g),
                to_byte(expected.b),
                to_byte(expected.a),
            ];
            assert_eq!(
                actual_bytes, expected_bytes,
                "{name}: dark() byte-quantized to {actual_bytes:?}, old literal \
                 quantized to {expected_bytes:?} (actual f32 {actual:?}, old \
                 literal f32 {expected:?})"
            );
        }
    }
}

#[derive(Debug, Clone, Copy, PartialEq)]
pub struct PanelStyle {
    pub fill: Color,
    pub stroke: Stroke,
    pub shadow: ShadowStyle,
    pub corner_radius: f32,
    pub padding: Insets,
}

#[derive(Debug, Clone, Copy, PartialEq)]
pub struct ShadowStyle {
    pub color: Color,
    pub blur_radius: f32,
    pub spread: f32,
    /// Directional offset (#507), threaded verbatim into the emitted
    /// [`crate::types::Shadow::offset_x`]/`offset_y` at every call site
    /// (`panel`/`glass_panel`/`toast_stack`/`card`) — see that field's own
    /// doc for the sign convention. `0.0, 0.0` for every token except
    /// `card_shadow`, which carries shadcn `shadow-sm`'s `1px` downward
    /// offset.
    pub offset_x: f32,
    pub offset_y: f32,
}

/// Material-style tonal elevation (#442): a literal black drop shadow is
/// the wrong tool once the surface it is cast over is already dark — over
/// a near-black `surface` (`WgpuTheme::dark()`'s own `rgb(10, 10, 10)`),
/// a black shadow's theoretical ceiling (fully opaque, pure black) is only
/// `surface`'s own near-zero level, no matter how high its alpha goes; to
/// a human eye it reads as no shadow at all. Material's dark-theme
/// elevation guidance solves this the same way: switch to a **lighter**
/// overlay once the surface crosses the midpoint, instead of a darker one.
///
/// `alpha` (the black branch's weight) is `card_shadow.color.a` as
/// authored for a *light* `surface` (#430) — reused there, divided by the
/// painter's `0.6` opacity factor (#1270) so the painted alpha is the CSS one. The
/// white branch cannot reuse it: this renderer blends in linear light
/// (the module-level color-space contract), where lightening a near-black
/// background is far more visually potent than darkening a near-white one
/// by the same nominal alpha — naively reusing `alpha` (effective, post
/// blur-opacity-fudge, `0.21`) for a white fill over `surface` overshoots
/// badly. `linear_alpha_for_srgb_blend` (#433) gives a surface-aware way
/// to scale a much weaker *nominal* composite alpha down to the actual
/// linear alpha this renderer needs.
///
/// `DARK_OVERLAY_NOMINAL_ALPHA` below was first tuned against a real
/// headless-Chrome capture of `examples/shadcn-parity`'s actual WebGPU
/// canvas pane — a sweep of nominal alphas against the default dark
/// theme's real `surface`/`card_fill` pair measured the halo at
/// on-screen byte 16 (page byte 10, `card_fill` byte ~22–23) for an
/// initially-shipped `0.15`.
///
/// **That measurement was not trustworthy evidence of this function's
/// real linear-space behavior.** Re-deriving the same sweep under the
/// assumption that the web canvas blends in *display* (sRGB) space, not
/// the linear space this module's own color-space contract specifies,
/// reproduces every measured byte in the sweep exactly — the web canvas
/// is evidently not blending where this renderer's docs say it does. On
/// a genuinely linear-blending backend (confirmed on CI's Lavapipe
/// harness, `card_shadow_vector_gpu.rs`'s dark-theme pixel test),
/// `0.15` overshot *past* `card_fill`'s own composited tone there (real
/// measured: `surface` byte 1, halo byte 7, `card_fill` byte 3) — a
/// "bigger card" regression, not a quantization artifact.
///
/// **A second, more fundamental problem** (missed on the first retune):
/// `card_fill` is only 92%-opaque, drawn directly over whatever sits
/// behind the *entire* card footprint — including this shadow's own
/// fill, which extends under the card, not just past its edges. So
/// `card_fill`'s own composited byte is coupled to this function's
/// output, not an independent ceiling to tune under: `card_byte =
/// round(255 * (0.92 * card_fill_linear + 0.08 * halo_linear))`. Working
/// that out against `surface`'s real byte (1): `card_byte` is `2` for
/// every `halo_byte` in `1..=5`, then `3` for `6..=18`, and so on — it
/// never sits *below* `halo_byte` once `halo_byte >= 2`. There is no
/// alpha that lands the halo strictly between `surface` and `card_fill`
/// on this backend; a second real CI run confirmed this exactly
/// (`background=[1]`, `halo=[2]`, `card interior=[2]` — a tie, not a
/// gap).
///
/// The only value in this coupled system where the halo doesn't tie or
/// exceed `card_fill` is `halo_byte == surface`'s own byte (here `1`) —
/// i.e. an alpha weak enough that the shadow is **not distinguishable
/// from the background at all** on this backend. `DARK_OVERLAY_NOMINAL_
/// ALPHA` below (`0.02`) is exactly that: picked with margin below the
/// threshold where the halo would round up past `surface`'s own byte,
/// confirmed against the same blend equation that matched all three
/// real CI runs to the byte. This ships **no visible dark-theme shadow
/// on this backend at all** — not a fix, just a confirmed non-regression
/// (no worse than before #442) — and **no visible difference on the
/// (sRGB-blending) web canvas either**: a fresh screenshot at this value
/// measures browser byte 10, identical to the page background. The real
/// fix needs the web canvas's blend space corrected, or more precision
/// than this 8-bit linear budget gives near-black composites — #464's
/// scope, not this token's. `card_shadow_vector_gpu.rs`'s dark-theme
/// pixel test asserts `halo >= background` (a tie is fine here) and
/// `halo < card_interior`
/// (never allowed to tie or exceed — that's the real regression) to
/// match this.
///
/// `DARK_OVERLAY_NOMINAL_ALPHA` was derived at `CALIBRATION_ALPHA` (`0.35`
/// — the real, literal `card_shadow.color.a` this was measured against on
/// CI's Lavapipe harness; kept at that historical value even though
/// `card_shadow`'s own *shipped default* is no longer `0.35`, since
/// `CALIBRATION_ALPHA` records what was actually measured, not whatever
/// the token happens to default to today) — a literal `0.02` would
/// silently ignore `alpha` entirely, so the *nominal* alpha fed to
/// `linear_alpha_for_srgb_blend` is scaled proportionally against `alpha /
/// CALIBRATION_ALPHA` instead: `alpha == CALIBRATION_ALPHA` reproduces the
/// byte-exact CI-confirmed value exactly (a no-op scale), and `alpha ==
/// 0.0` fully disables the shadow (not just shrinks it to the
/// near-invisible default). Every other `alpha` moves the derived overlay
/// in the same direction, but *not* linearly — `linear_alpha_for_srgb_
/// blend`'s own sRGB/linear conversion is a gamma curve, not a straight
/// line, so e.g. halving `alpha` does not exactly halve the final
/// `color.a`.
///
/// #507 dropped `card_shadow`'s shipped default from `0.35` to `0.05`
/// (undoing #430's compensating overtune now that #481 gives it a real
/// falloff) — purely mechanically, through this same formula: `0.02 *
/// (0.05 / 0.35)` ≈ `0.002857` nominal, which `linear_alpha_for_srgb_
/// blend` resolves to a final `color.a` of ≈`0.000362` against the
/// default theme's real `surface` (down from the pre-#507 ≈`0.002852` —
/// weaker by roughly the same `0.05 / 0.35` ratio the formula is linear
/// in at this low an alpha, not an independent retune of this function
/// itself). Strictly weaker than the pre-#507 value on every channel, so
/// the dark-theme non-regression invariant this function's ceiling and
/// `card_shadow_vector_gpu.rs`'s pixel test both guard (never tying or
/// exceeding `card_fill`'s own composited byte) only gets *more* margin,
/// never less.
///
/// This also means `alpha` is **not** safe to raise arbitrarily on a dark
/// surface: past roughly `0.396` (confirmed analytically against the same
/// Lavapipe-matching blend equation above, and independent of
/// `card_shadow`'s current shipped default — this ceiling is a property
/// of `DARK_OVERLAY_NOMINAL_ALPHA`/`CALIBRATION_ALPHA`'s own ratio, not of
/// whatever `alpha` a theme happens to ship), the scaled nominal alpha
/// crosses back over the exact threshold this function was tuned to stay
/// under, and the halo ties `card_fill`'s own composited byte again — the
/// same regression `card_shadow_vector_gpu.rs`'s dark-theme pixel test
/// guards against. No shipped theme crosses this today — the only
/// dark-surface theme, `WgpuTheme::dark`, now ships `card_shadow.color.
/// a: 0.05`, comfortably under (about 1/8th of) this `0.396` ceiling,
/// where pre-#507 it shipped the calibration value itself — but a future
/// dark theme author raising `card_shadow`'s alpha well past its default
/// should know this ceiling exists.
fn elevation_shadow_color(surface: Color, alpha: f32) -> Color {
    let luma = 0.2126 * surface.r + 0.7152 * surface.g + 0.0722 * surface.b;
    if luma < 0.5 {
        // See this function's own doc for the analytic derivation of this
        // value from CI's real Lavapipe readback, and for why it's scaled
        // by `alpha` instead of used verbatim.
        const DARK_OVERLAY_NOMINAL_ALPHA: f32 = 0.02;
        const CALIBRATION_ALPHA: f32 = 0.35;
        let scaled_nominal_alpha = DARK_OVERLAY_NOMINAL_ALPHA * (alpha / CALIBRATION_ALPHA);
        let white = Color::rgba(1.0, 1.0, 1.0, 1.0);
        let target_linear_alpha = linear_alpha_for_srgb_blend(white, surface, scaled_nominal_alpha);
        // Undo the `* 0.6` blur-opacity fudge `components::shadow::emit_shadow`
        // applies to `color.a` before the actual blend, so the *post-fudge*
        // alpha lands on `target_linear_alpha`.
        Color::rgba(1.0, 1.0, 1.0, target_linear_alpha / 0.6)
    } else {
        // #1270: the painter paints `color.a * SHADOW_PAINT_OPACITY`; undo it,
        // as the dark branch does, so the painted alpha is the CSS alpha.
        Color::rgba(0.0, 0.0, 0.0, alpha / SHADOW_PAINT_OPACITY)
    }
}

/// The flat factor `render::shadow` scales every shadow's `color.a` by before
/// painting (its blur-opacity fudge).
const SHADOW_PAINT_OPACITY: f32 = 0.6;

/// A Card shadow layer that is the CSS black shadow, as opposed to the dark
/// theme's tonal white overlay (#442), which is not a CSS shadow and keeps its
/// own calibrated alpha and falloff.
pub(crate) fn is_css_shadow_layer(layer: &ShadowStyle) -> bool {
    layer.color.r == 0.0 && layer.color.g == 0.0 && layer.color.b == 0.0
}

/// Solves the Card's black shadow layers for the target's blend space (#1270),
/// the way [`stroke_for_blend_space`] does for a translucent border: on a
/// `Linear` target, black at the CSS alpha blended in linear light is far
/// lighter than a browser's sRGB blend, so each layer's alpha becomes the
/// linear alpha that reproduces the sRGB composite over `backdrop` (layers
/// compose in order, each over the previous result). `SrgbDirect` and the
/// dark theme's tonal overlay layers are unchanged.
pub(crate) fn card_shadow_for_blend_space(
    layers: [ShadowStyle; 2],
    backdrop: Color,
    space: BlendSpace,
) -> [ShadowStyle; 2] {
    if space == BlendSpace::SrgbDirect || backdrop.a < 1.0 - 1.0 / 512.0 {
        return layers;
    }
    let mut under = backdrop;
    layers.map(|layer| {
        if !is_css_shadow_layer(&layer) {
            return layer;
        }
        let css = layer.color.with_alpha(layer.color.a * SHADOW_PAINT_OPACITY);
        let linear = linear_alpha_for_srgb_blend(css, under, css.a);
        under = srgb_over(css, under);
        ShadowStyle {
            color: layer.color.with_alpha(linear / SHADOW_PAINT_OPACITY),
            ..layer
        }
    })
}

/// Glass panel/sheet chrome (#187): a translucent, backdrop-blurred panel
/// with a solid-color fallback for "reduce transparency" and low-quality
/// mode. Carries both the blur-mode tint and the fallback's opaque fill —
/// [`components::glass_panel`](crate::components::glass_panel) picks which
/// one actually paints based on the [`GlassMode`] the caller passes in.
#[derive(Debug, Clone, Copy, PartialEq)]
pub struct GlassStyle {
    /// Translucent color mixed over the blurred backdrop in
    /// [`GlassMode::Blur`].
    pub tint: Color,
    /// Opaque fill painted instead, with no blur pass at all, in
    /// [`GlassMode::Solid`].
    pub solid_fill: Color,
    pub stroke: Stroke,
    pub shadow: ShadowStyle,
    pub corner_radius: f32,
    pub padding: Insets,
    /// Blur strength in logical px, forwarded to `Primitive::Backdrop`.
    /// Unused in [`GlassMode::Solid`] (no `Backdrop` is emitted at all).
    pub blur_radius: f32,
}

/// Which chrome [`components::glass_panel`](crate::components::glass_panel)
/// paints. The caller decides — from the host's "reduce transparency"
/// accessibility setting, a low-quality/low-GPU-tier mode, or just always
/// wanting the solid look — `glass_panel` itself has no notion of settings.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum GlassMode {
    /// Real backdrop blur (`Primitive::Backdrop` + a translucent tint).
    Blur,
    /// Opaque fallback: identical shape to [`PanelStyle`]'s plain `panel()`,
    /// so it costs exactly what a non-glass panel costs — no blur pass runs.
    Solid,
}

/// Root theme for the wgpu UI backend. A thin wrapper around [`ThemeTokens`]
/// — `tokens` is the *only* stored state. `panel_compact` / `panel_style` /
/// `title_style` / `body_style` / `button_style` / … are all methods that
/// derive their result from `self.tokens` on every call, never a cached
/// field, so swapping `self.tokens` (directly, or by assigning a whole new
/// `WgpuTheme`) can never leave some other field stale (issue #205 Codex
/// round 1 — an earlier revision cached `panel`/`title_style`/`body_style`
/// as plain fields computed once in `Default::default()`, which went stale
/// the moment a caller swapped only `tokens`).
///
/// [`Default`] is [`Self::light`], shadcn/ui's own light-first convention
/// (#549); [`Self::dark`] is the explicit dark-palette opt-in. Either way,
/// a per-product palette swap only needs a different `ThemeTokens` value.
#[derive(Debug, Clone, Copy, PartialEq)]
pub struct WgpuTheme {
    pub tokens: ThemeTokens,
}

/// Semantic color + geometry tokens that variant resolvers consume. Mirrors
/// the shadcn CSS variable palette (`--primary`, `--muted`, `--ring`, …) in
/// struct form — no utility-string parsing, no runtime theming layer yet.
///
/// The shared spacing scale also carries widget-specific button, badge,
/// slider, and dot metrics.
#[derive(Debug, Clone, Copy, PartialEq)]
pub struct ThemeTokens {
    pub primary: Color,
    pub primary_foreground: Color,
    pub primary_ring: Color,
    pub muted: Color,
    pub muted_foreground: Color,
    pub surface: Color,
    pub surface_foreground: Color,
    pub border: Color,
    pub destructive: Color,
    pub destructive_foreground: Color,
    pub secondary: Color,
    pub secondary_foreground: Color,
    /// shadcn's `--accent`/`--accent-foreground` (#509) — the hover/
    /// highlight fill real shadcn's `Outline` button (and menu/command
    /// item hover, not yet implemented here) resolves to, distinct from
    /// `primary` even though `WgpuTheme::dark()`'s own palette happens to
    /// pin it to the exact same numbers `secondary`/`secondary_foreground`
    /// already carry (`examples/shadcn-parity/tokens.css`'s pinned `.dark`
    /// block: `--accent`/`--secondary` are both `oklch(0.269 0 0)`,
    /// `--accent-foreground`/`--secondary-foreground` both
    /// `oklch(0.985 0 0)` — true in the pinned light block too, so
    /// `WgpuTheme::light()` pins them equal as well). Not derived from
    /// `secondary` at resolve time (a `WgpuTheme` can retheme one without
    /// the other), just defaulted to equal values in both constructors.
    pub accent: Color,
    pub accent_foreground: Color,
    pub success: Color,
    pub success_foreground: Color,
    pub warning: Color,
    pub warning_foreground: Color,
    pub card_fill: Color,
    /// Optional floating-surface background and foreground, mirroring
    /// --popover and --popover-foreground. Defaults to card and body colors.
    pub popover_colors: Option<(Color, Color)>,
    pub card_border: Color,
    /// Base tone for body copy; `Body`/`Muted`/`Caption` text variants are
    /// this color at different alpha.
    pub body_foreground: Color,
    /// `ButtonVariant::Default`'s idle fill/label (#522) — shadcn's own
    /// `bg-primary`/`text-primary-foreground` recipe for this variant, so
    /// these equal `primary`/`primary_foreground` in both `WgpuTheme::
    /// dark()` (real shadcn dark-mode tokens) and `WgpuTheme::light()`
    /// (real shadcn light-mode tokens — a near-black fill with a
    /// near-white label, the mode-swapped counterpart of the dark pair).
    /// Kept as their own fields rather than a flat reuse of `primary`/
    /// `primary_foreground` so a palette can give this one variant a
    /// different idle look without recoloring `primary`'s many other,
    /// unrelated consumers (progress/slider fill, switch/toggle "on" state,
    /// checkbox fill, segmented-control active label) — the same reasoning
    /// #424/#471 used to split `input_focus_stroke`/`input_selection_fill`
    /// off `primary`.
    pub button_default_idle_fill: Color,
    pub button_default_idle_label: Color,
    /// `ButtonVariant::Default`'s hover/pressed fill+label (#480) —
    /// `render_button` paints these on a plain mouse hover, not just a
    /// press (#366). Mirrors shadcn's own `hover:bg-primary/90` convention
    /// (the *same* color as the idle fill, just 90%-alpha) by deriving from
    /// [`Self::button_default_idle_fill`] rather than hardcoding a second,
    /// independent color (#522 revisits the pre-#522 rationale here, which
    /// hardcoded this pair to literal `primary`/`primary_foreground` so the
    /// hover look would differ visibly from an `idle_fill` that, before
    /// #522, deliberately diverged from `primary` — now that `idle_fill`
    /// *is* `primary`, a flat `primary` reuse here would make hover
    /// indistinguishable from idle). The label is unchanged from
    /// [`Self::button_default_idle_label`] — shadcn's hover state never
    /// recolors the label, only the fill's translucency.
    pub button_default_active_fill: Color,
    pub button_default_active_label: Color,
    pub button_secondary_idle_fill: Color,
    pub button_ghost_idle_fill: Color,
    pub button_ghost_active_fill: Color,
    /// Caption text color painted on top of an active/primary fill — must
    /// contrast with [`Self::primary`], not with the page background, so
    /// each theme picks whichever polarity actually contrasts with its own
    /// `primary` (`dark()`'s `primary` is near-white, so this is near-black
    /// there; `light()`'s `primary` is near-black, so this is near-white
    /// there — #549 follow-up review: a flat literal shared between both
    /// constructors read fine against `dark()`'s own `primary` but was
    /// effectively invisible against `light()`'s, the same "copied a
    /// dark-mode-shaped literal into light() unchanged" bug class as
    /// `glass_solid_fill`/`glass_tint`, see [`WgpuTheme::light`]'s own doc).
    /// Currently unreached by any in-tree renderer ([`WgpuTheme::
    /// text_style_active`]'s own doc), but public API, so a caller who does
    /// reach it must not get a silently invisible result either.
    pub caption_on_primary: Color,
    /// Brighter fill used by a selected [`CardStyle`] — an "elevated
    /// surface" tone. `InputStyle` no longer has a focus-only fill variant
    /// (#540): shadcn's real `Input` recipe never conditions its
    /// `dark:bg-input/30` background on `focus-visible`, only the border/
    /// ring do, so painting a brighter fill on focus was this renderer's
    /// own invention, not a shadcn behavior to preserve.
    pub card_selected_fill: Color,
    /// shadcn's `--input` token (#433) — a separate, slightly stronger
    /// color than [`Self::border`] (shadcn's real pinned dark theme: 15%
    /// vs 10% white alpha) used for `border-input` and as the base of the
    /// idle [`InputStyle`]'s faint `dark:bg-input/30` fill. The compiled
    /// Tailwind rule for a `/<n>` opacity modifier on a `var()`-sourced
    /// color is `color-mix(in oklab, var(--input) <n>%, transparent)`
    /// (see `examples/shadcn-parity/mikui.css`'s `.dark .btn-outline`
    /// rule for a pinned example) — mixing-with-transparent *scales* the
    /// color's own alpha rather than overriding it, so `WgpuTheme::input`
    /// starts from `input.a * 0.30`, not a flat 30%-alpha tint. That's the
    /// literal sRGB-space alpha shadcn composites; a later review (#433)
    /// found this renderer's own linear-space blend (correct for
    /// anti-aliased text, see [`crate::types::Color`]'s color-space
    /// contract) renders that same nominal alpha visibly brighter than a
    /// browser would, so `WgpuTheme::input` corrects it via
    /// [`crate::types::linear_alpha_for_srgb_blend`] rather than using
    /// `input.multiply_alpha(0.30)` directly.
    pub input: Color,
    /// Multiplier (`0.0..=1.0`) on the idle [`InputStyle`]'s tinted fill
    /// (#433 review follow-up): shadcn's real recipe is `bg-transparent
    /// dark:bg-input/30` — the tint is a **dark-mode-only** variant; a
    /// light theme's idle input background is fully transparent, not a
    /// lighter version of the same tint. `WgpuTheme` has no explicit
    /// light/dark flag (by design — this module's own tests prove
    /// arbitrary token swapping, not a mode enum), so this is
    /// the seam a theme uses to say "I'm a light palette, skip the tint"
    /// without `WgpuTheme::input` needing to detect that itself.
    /// `WgpuTheme::dark()` keeps this at `1.0` (today's dark-mode tint);
    /// `WgpuTheme::light()` sets it to `0.0`.
    ///
    /// #492: `button_style`'s `ButtonVariant::Outline` arm reuses this same
    /// scalar for its *hover* fill, not just `InputStyle`'s idle one — real
    /// shadcn's outline-button hover recipe has the identical light/dark
    /// split (`hover:bg-accent` in light, `dark:hover:bg-input/50` in
    /// dark), so the same "which palette am I" seam applies there too,
    /// `lerp`-ing between the two instead of a hard light/dark branch.
    pub input_idle_fill_opacity: f32,
    /// Focused [`InputStyle`]'s `stroke` (#424) — split off `primary`
    /// specifically so a theme can fix the focus-visible border's contrast
    /// without recoloring `primary`'s many other, non-focus consumers
    /// (progress/slider fill, switch/toggle "on" state, checkbox fill,
    /// segmented-control active label — see `grep -n "tokens\.primary\b"`).
    /// Every other focus-visible resolver in this file already draws its
    /// ring from [`Self::primary_ring`] (`ButtonStyle::focus_ring_color`,
    /// `ScrollAreaStyle::focus_ring_color`) —
    /// `WgpuTheme::input`'s focused `stroke` was the one holdout still
    /// reusing `primary` directly. #424 initially defaulted this to
    /// `primary`'s own value so splitting it off wouldn't change
    /// `WgpuTheme::default()`'s then-current appearance; #520 removed that
    /// divergence by switching the default to `primary_ring` too, matching
    /// real shadcn's `focus-visible:border-ring` recipe (the same `--ring`
    /// token every other resolver above already reads) instead of the
    /// higher-contrast, non-shadcn gray #424 pinned. `WgpuTheme::light()`
    /// also sets this to its own (lighter) `primary_ring`, for the same
    /// reason.
    pub input_focus_stroke: Color,
    /// [`InputStyle::selection_fill`]'s base color, pre-alpha (#471) — split
    /// off `primary` the same way #424 split `input_focus_stroke` off it,
    /// and for the same reason: `primary` drives several unrelated
    /// non-focus consumers (progress/slider fill, switch/toggle "on" state,
    /// checkbox fill, segmented-control active label), so recoloring it
    /// directly to fix one resolver's contrast would be a much wider design
    /// call than this field needs. Defaults to `primary`'s own value so
    /// `WgpuTheme::dark()`'s palette (already high-contrast against its
    /// dark surfaces) renders unchanged; unlike #424's focus-stroke fix,
    /// `WgpuTheme::light()` does *not* set this to `primary_ring` either
    /// — real shadcn's light-mode selection recipe
    /// (`selection:bg-primary`) is light mode's own `--primary`, a
    /// near-black `oklch(0.205 0 0)`, not a mid-gray ring color. The
    /// resolver that reads this (`WgpuTheme::input`) still applies the same
    /// `multiply_alpha(0.4)` on top, same as before the split, so selected
    /// text painted in the existing (unchanged) text color stays legible —
    /// adopting real shadcn's full-opacity fill plus its
    /// `selection:text-primary-foreground` inverted text color is deferred
    /// to #476, which needs a new selected-text-color field and a
    /// `text_field.rs` render change, not just a `ThemeTokens` value.
    pub input_selection_fill: Color,
    /// Alpha a focused *invalid* `TextField`'s additive ring (#480) is
    /// composited at, mirroring [`Self::input_idle_fill_opacity`]'s
    /// per-theme-token seam (`WgpuTheme` has no light/dark flag by
    /// design — see that field's own doc comment). shadcn's recipe is
    /// `aria-invalid:ring-destructive/20` in light mode, brightened to
    /// `dark:aria-invalid:ring-destructive/40` so the tint stays visible
    /// against a dark background (#394's own DOM analogue in
    /// `crates/web/styles.css` carries both). `WgpuTheme::dark()` sets
    /// this to the `0.4` dark-mode value; `WgpuTheme::light()` sets it
    /// to the light-mode `0.2`.
    pub input_invalid_focus_ring_alpha: f32,
    /// Recessed-surface tone shared by the slider and progress-bar track.
    pub surface_sunken: Color,
    pub scrollbar_track: Color,
    pub swatch_stroke: Color,
    /// Full-viewport dimming scrim painted behind an open dialog's panel
    /// (#188). Deliberately its own token rather than a `surface` alpha
    /// derivative — unlike every other surface, it paints over *all*
    /// underlying content, not just the space its own widget occupies, so
    /// it warrants a dedicated, independently-tunable darkness.
    pub backdrop: Color,
    /// Floating panel, glass panel, and toast shadow, used as authored.
    pub shadow: ShadowStyle,
    /// The `shadow-sm`-equivalent elevation shadow a real shadcn `Card`
    /// always paints (#415) — deliberately its own, much subtler token
    /// rather than reusing `shadow` (tuned for a floating `panel`/
    /// `glass_panel`/`toast_stack`, not a lightweight card): a card's
    /// chrome should read as a shallow lift off the page, not a hovering
    /// overlay. See [`WgpuTheme::card_elevated`].
    ///
    /// `color`'s RGB channels are a light-theme-tuned literal only —
    /// [`WgpuTheme::card_elevated`] does not paint them verbatim. A
    /// literal black shadow is structurally invisible once `surface`
    /// itself is already near-black (#442: the theoretical ceiling is
    /// `surface`'s own near-zero level, no matter how opaque the shadow
    /// gets), so `card_elevated` re-derives the actual hue from
    /// `surface`'s own luma each time, reusing only `color.a`,
    /// `blur_radius`, and `spread` from this token verbatim. See
    /// `elevation_shadow_color`.
    ///
    /// Two elements (#516), one per CSS layer of shadcn's real `shadow-sm`
    /// (`crates/web/src/styles.css`'s own `.card` rule: `0 1px 3px 0
    /// rgb(0 0 0 / 0.1), 0 1px 2px -1px rgb(0 0 0 / 0.1)`) — #415/#430/#507
    /// shipped only a single-layer approximation (closer to Tailwind v4's
    /// weaker `shadow-xs`) rather than the two literal CSS layers the live
    /// fixture's `Card` element — and this crate's own `crates/web` DOM
    /// renderer — actually paint. `render::shadow::shadow_vertices` already
    /// threads a `Shadow`'s `spread` through unclamped (#516) — needed for
    /// this second layer's literal `-1px` CSS spread — and
    /// `components::card::card` now loops `emit_shadow` once per element
    /// instead of assuming exactly one shadow.
    ///
    /// A real-Chrome byte-for-byte comparison (`examples/shadcn-parity`'s
    /// `webgpu.html` vs. its `shadcn.html` DOM reference pane, same probe
    /// column directly under the card's bottom edge, both themes, before vs.
    /// after this change — see [`WgpuTheme::card_elevated`]'s own doc for
    /// the full table and methodology) confirms a real, previously-reported
    /// gap on light theme: this renderer's card is a fraction of a pixel
    /// taller than the DOM reference's own (its top and left edges land on
    /// the exact same row/column as Chrome's, crisp and within a few bytes
    /// — only the bottom edge sits ~0.6px lower, splitting the border's own
    /// analytic-AA fringe across two rows there instead of one; a
    /// pre-existing sub-pixel sizing difference, not something this change
    /// touches), so naively comparing "row N past the border" in each image
    /// is misleading. Estimating the border's own (known, from the crisp
    /// top/left edges) contribution to that straddled row and attributing
    /// the rest of the falloff band to the shadow itself shows the pre-#516
    /// single layer carried only about a third of Chrome's real shadow-sm
    /// density — genuinely too faint, matching the issue's original report
    /// — and this literal two-layer implementation brings it to roughly
    /// 80-85%. On the dark default theme, before and after are
    /// byte-identical at this probe (confirmed, not assumed): the derived
    /// white-overlay alpha is so tiny against the near-black
    /// `surface` that doubling it per layer still rounds to the same 8-bit
    /// value (#442/#464's own pre-existing readback floor, out of this
    /// issue's scope).
    pub card_shadow: [ShadowStyle; 2],
    /// Translucent tint mixed over the real backdrop blur behind a glass
    /// panel (#187) — darker and lower-alpha than `surface`, since the blur
    /// itself already carries most of the backdrop's own color.
    pub glass_tint: Color,
    /// Opaque fallback fill for a glass panel's "reduce transparency" /
    /// low-quality-mode solid chrome (#187) — close to `surface` but a
    /// touch brighter, so a glass panel doesn't read as a plain `panel()`.
    pub glass_solid_fill: Color,
    /// Named geometry scale (corner radii, hairline stroke width, panel
    /// padding) — the "spacing" half of issue #205's color-and-spacing
    /// token set.
    pub spacing: SpacingTokens,
}

/// Named geometry scale consumed by [`WgpuTheme`]'s resolver methods in
/// place of inline corner-radius / stroke-width / padding literals. Values
/// mirror a small Tailwind-style scale (`rounded-sm` .. `rounded-2xl`)
/// rather than one bespoke number per widget, so most widgets share one of
/// a handful of named radii.
#[derive(Debug, Clone, Copy, PartialEq)]
pub struct SpacingTokens {
    /// Hairline border/stroke width used by nearly every stroked widget.
    pub stroke_width_hairline: f32,
    pub radius_tight: f32,
    pub radius_compact: f32,
    pub radius_card: f32,
    pub radius_relaxed: f32,
    pub radius_swatch: f32,
    pub radius_panel: f32,
    pub padding_panel: f32,
    pub radius_panel_roomy: f32,
    pub padding_panel_roomy: f32,
    /// Default backdrop-blur strength (logical px) for
    /// [`WgpuTheme::glass_panel_style`] (#187).
    pub blur_radius_glass: f32,
    /// Fixed button height (#287) — previously a `walker.rs`-local
    /// `BUTTON_HEIGHT_PX` constant the `mikui_layout::LeafMeasure`
    /// implementation had no way to read; now the single source of truth
    /// for both `walker::render_button` and `walker::WgpuLeafMeasure`.
    pub button_height: f32,
    /// Horizontal padding added on each side of a button's label to get
    /// its final width (#287) — previously `walker.rs`-local
    /// `BUTTON_PADDING_X_PX`.
    pub button_padding_x: f32,
    /// Label metrics for the default button size.
    pub button_label: FontMetrics,
    /// Optional per-size label metrics. Omitted sizes use `button_label`.
    pub button_label_sm: Option<FontMetrics>,
    pub button_label_lg: Option<FontMetrics>,
    pub button_label_icon: Option<FontMetrics>,
    pub badge: BadgeSizeTokens,
    pub badge_sm: BadgeSizeTokens,
    pub slider_thumb_diameter: f32,
    pub slider_hit_padding: f32,
    pub slider_value_label: FontMetrics,
    pub slider_value_label_gap: f32,
    /// Fixed text-input height (#433), mirroring shadcn `Input`'s `h-9`
    /// (36px) the same way [`Self::button_height`] mirrors a button's own
    /// fixed height — previously `walker::WgpuLeafMeasure::measure_text_field`
    /// derived the height from `InputStyle`'s line-height + padding alone,
    /// which with the recipe's small vertical padding landed well short of
    /// shadcn's fixed box.
    pub input_height: f32,
}

/// Font dimensions in logical pixels.
#[derive(Debug, Clone, Copy, PartialEq)]
pub struct FontMetrics {
    pub font_size_px: f32,
    pub line_height_px: f32,
}

/// Content insets and label metrics for a badge size.
#[derive(Debug, Clone, Copy, PartialEq)]
pub struct BadgeSizeTokens {
    pub padding: Insets,
    pub label: FontMetrics,
}

pub(crate) const TEXT_SM: FontMetrics = FontMetrics {
    font_size_px: 14.0,
    line_height_px: 20.0,
};

const BODY_TEXT: FontMetrics = FontMetrics {
    font_size_px: 13.0,
    line_height_px: 18.0,
};

/// Two-state marker for interactive widgets. `Active` means "currently
/// selected / pressed / toggled on" (shadcn calls this `data-state=open` on
/// Toggle / Checkbox). It is orthogonal to `ButtonVariant`.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum ButtonState {
    Idle,
    Active,
}

/// Button look-and-feel variant, matching shadcn's six canonical variants.
///
/// - `Default` — prominent filled button (primary action).
/// - `Destructive` — reserved for delete / remove (red tint).
/// - `Outline` — transparent fill, visible border. Used by inspector chips.
/// - `Secondary` — muted filled button.
/// - `Ghost` — no fill, hover/active only. Used by inspector steppers and
///   the explorer toggle.
/// - `Link` — text-only, no chrome. Reserved.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum ButtonVariant {
    Default,
    Destructive,
    Outline,
    Secondary,
    Ghost,
    Link,
}

/// Button size, matching shadcn's four canonical sizes.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum ButtonSize {
    Default,
    Sm,
    Lg,
    Icon,
}

/// Text semantic variant, matching the heading/body ladder in shadcn
/// typography. Resolved by [`WgpuTheme::text_style`] into a concrete
/// [`TextStyle`].
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum TextVariant {
    /// Panel / card title (used as `title_style`).
    Heading,
    /// Amber-tinted subheading used inside panels (e.g. "Terrain patch").
    Subheading,
    /// Default paragraph body copy.
    Body,
    /// Dimmer, smaller body text for secondary lines (row details, etc.).
    Muted,
    /// Very small, end-aligned caption (toolbar shortcut digits).
    Caption,
}

/// Concrete, resolved button look-and-feel. Lower-level widgets
/// (`widgets::button_with`) take this directly. Higher-level widgets take
/// `(variant, size)` and resolve through [`WgpuTheme::button_style`].
///
/// #492: real shadcn's `Outline` recipe also carries `shadow-xs` (a subtle
/// `0 1px 2px 0 rgb(0 0 0 / 0.05)` idle-state box-shadow,
/// `examples/shadcn-parity/mikui.css`'s own `.btn-outline.parity-btn` rule)
/// with no field here to represent it — verified directly against
/// `examples/shadcn-parity/shadcn.html`'s pinned class lists that
/// `Default`'s own real recipe (`bg-primary text-primary-foreground
/// hover:bg-primary/90`, no `shadow-xs` at all) does *not* also carry one:
/// `Outline` is the only Button variant shadcn gives a shadow. This crate
/// does have real shadow-rendering infrastructure already (`Shadow`/
/// `ShadowStyle`/`render::shadow`, backing `Card`'s own `card_shadow`
/// elevation via [`WgpuTheme::card_elevated`]) — adding a field here would
/// be wiring, not new infrastructure, and genuinely *would* be more
/// faithful to shadcn (`Outline` really is the one variant that has a
/// shadow). Dropped anyway, not because it would be wrong to add: the
/// issue this fix closes (#492) scopes it as "evaluate ... or whether
/// that's acceptable to drop," explicitly inviting this as a valid
/// outcome, and no `ButtonStyle` variant paints a shadow today — picking
/// up a real, barely-visible-at-1px/5%-alpha elevation feature for one
/// variant, with its own `shadow`-field plumbing through both
/// `render_button` and `components::button::button_with`, is a
/// disproportionate scope increase for a fix whose actual bug is a hover-
/// fill color token, not elevation.
#[derive(Debug, Clone, Copy, PartialEq)]
pub struct ButtonStyle {
    pub idle_fill: Color,
    pub idle_stroke: Color,
    pub idle_label: Color,
    pub active_fill: Color,
    pub active_stroke: Color,
    pub active_label: Color,
    pub corner_radius: f32,
    pub stroke_width: f32,
    pub label_style: TextStyle,
    /// Horizontal padding per side for intrinsic measurement.
    pub padding_x: f32,
    /// Color of the outer ring drawn when the button has keyboard/gamepad
    /// focus (#186). Same token across every variant — shadcn's `ring` is a
    /// single accent color regardless of button look, so a focused Outline
    /// button and a focused Default button draw the same ring.
    pub focus_ring_color: Color,
    /// Backdrop `crate::components::disabled_dim` (#506, crate-private —
    /// not an intra-doc link here since it's less visible than this public
    /// field) solves the disabled-state alpha against, when this style is
    /// used through the low-level, context-free `components::button`/
    /// `button_with` API directly (no real ambient render context to read)
    /// **and** that caller passes `supports_disabled_layers: false` (the
    /// only case this field is still read at all — #558 vibrancy review
    /// round 12 added a `true` path that defers to the real GPU compositor
    /// instead of this guess entirely; see `button_with`'s own doc). `card_fill`
    /// is only a best guess here (#506 review round 5: a real app's
    /// disabled `Button` isn't always inside a `Card` — the page itself,
    /// or a `bg-*` `View`, are just as real) — `walker::render_button`,
    /// the path every actual app tree renders through, ignores this field
    /// entirely and uses `WgpuRenderCtx::current_background`'s real
    /// ambient value instead.
    pub disabled_backdrop: Color,
}

/// Concrete, resolved slider look-and-feel.
#[derive(Debug, Clone, Copy, PartialEq)]
pub struct SliderStyle {
    pub track_fill: Color,
    pub track_stroke: Color,
    pub track_stroke_width: f32,
    pub track_corner_radius: f32,
    pub filled_fill: Color,
    pub thumb_fill: Color,
    pub thumb_stroke: Color,
    pub thumb_diameter: f32,
    /// Extra vertical padding added to the hit rect so the control is easy
    /// to grab — rendered track height stays at `rect.size.height`.
    pub hit_padding: f32,
    /// Text style for the live value label
    /// [`slider_with_label`](crate::components::slider_with_label) draws
    /// above the thumb while dragging (#190).
    pub value_label_style: TextStyle,
    /// Vertical gap between the thumb and the value label above it.
    pub value_label_gap: f32,
}

/// Concrete, resolved Switch look-and-feel for one size, from the measured
/// values. The colours are as CSS states them.
#[derive(Debug, Clone, Copy, PartialEq)]
pub struct ToggleStyle {
    pub off_fill: Color,
    pub on_fill: Color,
    /// The border of a valid switch without keyboard focus.
    pub track_stroke: Color,
    pub focus_stroke: Color,
    pub invalid_stroke: Color,
    /// The border's width, which the thumb sits inside.
    pub track_stroke_width: f32,
    /// The thumb of a switch that is off.
    pub off_thumb_fill: Color,
    /// The thumb of a switch that is on.
    pub on_thumb_fill: Color,
    /// The ring outside a focused switch.
    pub focus_ring: Color,
    /// The ring outside an invalid switch, focused or not.
    pub invalid_ring: Color,
    pub ring_width: f32,
    /// The track's size, unless a node sets `width` or `height`.
    pub width: f32,
    pub height: f32,
    pub thumb_size: f32,
    /// How far the hit rect reaches past each side of the track.
    pub hit_outset: Insets,
    /// The opacity of a disabled switch as a whole.
    pub disabled_opacity: f32,
    /// Text style for the optional label (#580).
    pub label_style: TextStyle,
    /// Horizontal gap between the track and the label.
    pub label_gap: f32,
}

/// Concrete, resolved checkbox look-and-feel (#581): a square box with a
/// border, filled solid once checked, with a small inset "indicator"
/// quad distinguishing checked (a centered square) from indeterminate (a
/// centered horizontal dash) — see
/// [`crate::components::checkbox`]'s own doc for why this is quad-only
/// rather than a drawn checkmark glyph (no icon atlas / bitmap-font glyph
/// coverage to lean on for one yet).
#[derive(Debug, Clone, Copy, PartialEq)]
pub struct CheckboxStyle {
    pub idle_fill: Color,
    pub checked_fill: Color,
    pub border: Color,
    pub border_width: f32,
    pub corner_radius: f32,
    /// Fill of the inner checked/indeterminate indicator — shadcn's own
    /// `text-primary-foreground`, painted on top of `checked_fill`.
    pub indicator_fill: Color,
    /// Extra padding added to the hit rect.
    pub hit_padding: f32,
}

/// Concrete, resolved look-and-feel for `Select`'s open option list
/// (#581) — a vertical stack of plain-text rows below the trigger, the
/// `highlighted` one tinted (shadcn's own `SelectItem`'s `focus:bg-accent
/// focus:text-accent-foreground`), the `selected` one in a distinct label
/// color, matching every other #580/#581 widget's "the renderer never
/// invents a palette, only `WgpuTheme` does" rule. The trigger itself
/// reuses [`InputStyle`] (via `WgpuTheme::input`) directly rather than
/// its own style struct — see `bridge::builtins::SelectRenderer`'s own
/// doc for why.
#[derive(Debug, Clone, Copy, PartialEq)]
pub struct SelectListStyle {
    pub list_fill: Color,
    pub list_stroke: Color,
    pub list_stroke_width: f32,
    pub corner_radius: f32,
    /// Row background painted behind the `highlighted` option only.
    pub option_highlighted_fill: Color,
    pub label_idle: Color,
    /// Label color for the `selected` option specifically — shadcn's own
    /// `SelectItem` has no bold/weight change for this, just this color
    /// shift (plus a check-mark glyph this minimal implementation omits).
    pub label_selected: Color,
    pub label_style: TextStyle,
}

/// Concrete, resolved radio-group look-and-feel (#581): a vertical stack
/// of rows, each a circular outline with a centered dot once selected —
/// unlike [`CheckboxStyle`]'s square box, the ring itself never fills
/// solid; only the inner dot ([`indicator_fill`](Self::indicator_fill))
/// appears or disappears, matching shadcn's own `RadioGroupItem` look
/// (and native `<input type="radio">`'s own rendering).
#[derive(Debug, Clone, Copy, PartialEq)]
pub struct RadioGroupStyle {
    pub ring_fill: Color,
    pub border: Color,
    pub border_width: f32,
    /// Diameter of the circular ring each option is drawn into.
    pub indicator_diameter: f32,
    /// Fill of the inner dot painted once an option is selected —
    /// shadcn's own `text-primary` dot.
    pub indicator_fill: Color,
    /// Fixed height of each option's row (ring + label), including any
    /// vertical breathing room around the ring.
    pub row_height: f32,
    /// Horizontal gap between the ring and its label.
    pub label_gap: f32,
    pub label_style: TextStyle,
}

/// Concrete, resolved segmented-select look-and-feel — one continuous pill
/// track with a sliding highlight behind the selected segment.
#[derive(Debug, Clone, Copy, PartialEq)]
pub struct SegmentedStyle {
    pub track_fill: Color,
    pub track_stroke: Color,
    pub track_stroke_width: f32,
    pub track_corner_radius: f32,
    pub highlight_fill: Color,
    /// Gap kept between the highlight and the track edge/neighbouring
    /// segments on every side.
    pub highlight_inset: f32,
    pub segment_corner_radius: f32,
    pub label_idle: Color,
    pub label_active: Color,
    pub label_style: TextStyle,
}

/// Concrete, resolved progress-bar look-and-feel (#191, C6 of #173). Shares
/// its track/fill shape with [`SliderStyle`] minus the thumb — a progress
/// bar is non-interactive, so there is nothing to grab.
#[derive(Debug, Clone, Copy, PartialEq)]
pub struct ProgressBarStyle {
    pub track_fill: Color,
    pub track_stroke: Color,
    pub track_stroke_width: f32,
    pub corner_radius: f32,
    pub filled_fill: Color,
}

/// Concrete, resolved counter-chip look-and-feel (#191, C6 of #173). A
/// single fixed look (no variant axis) — like [`SliderStyle`] /
/// [`ScrollbarStyle`], this atom doesn't need a cva-style variant/size pair.
#[derive(Debug, Clone, Copy, PartialEq)]
pub struct CounterChipStyle {
    pub chip_fill: Color,
    pub chip_stroke: Color,
    pub chip_stroke_width: f32,
    pub corner_radius: f32,
    pub padding: Insets,
    pub icon_tint: Color,
    pub count_style: TextStyle,
    pub tooltip_fill: Color,
    pub tooltip_stroke: Color,
    pub tooltip_stroke_width: f32,
    pub tooltip_corner_radius: f32,
    pub tooltip_padding: Insets,
    pub tooltip_text_style: TextStyle,
    /// Vertical gap between the chip's top edge and the tooltip bubble.
    pub tooltip_gap: f32,
}

/// Concrete, resolved text input look-and-feel. This is a lightweight
/// shadcn "Input" analogue for immediate-mode UI fields.
#[derive(Debug, Clone, Copy, PartialEq)]
pub struct InputStyle {
    pub fill: Color,
    pub stroke: Color,
    pub text_color: Color,
    pub text_style: TextStyle,
    pub corner_radius: f32,
    pub stroke_width: f32,
    pub padding: Insets,
    /// Background of the selection highlight drawn behind selected text
    /// (#185). #504: solid (no alpha-multiplier) like shadcn's real
    /// `::selection` recipe (`selection:bg-primary`, no `/NN` opacity
    /// suffix) — [`Self::selected_text_color`] is what keeps the
    /// overlapped text legible now, not a translucent fill letting the
    /// unchanged `text_color` show through.
    pub selection_fill: Color,
    /// Color painted over the selected text itself (#504), mirroring
    /// shadcn's paired `selection:text-primary-foreground` — without this,
    /// selected text kept the plain `text_color` regardless of selection
    /// state, so solid-izing `selection_fill` above alone would have made
    /// selected glyphs *less* legible, not more.
    pub selected_text_color: Color,
    /// Color of the caret bar and of the underline drawn beneath an
    /// in-progress IME composition (#185).
    pub caret_color: Color,
}

/// Concrete, resolved modal dialog look-and-feel (#188): the full-viewport
/// backdrop scrim plus the panel chrome its content sits in.
#[derive(Debug, Clone, Copy, PartialEq)]
pub struct DialogStyle {
    pub backdrop: Color,
    pub panel: PanelStyle,
}

/// Concrete, resolved scrollbar look-and-feel. The caller supplies the
/// precomputed track and thumb rects; the widget just emits the pill quads.
#[derive(Debug, Clone, Copy, PartialEq)]
pub struct ScrollbarStyle {
    pub track_fill: Color,
    pub thumb_fill: Color,
    /// Smallest the thumb is allowed to shrink to, in track pixels, no
    /// matter how long the content is relative to the viewport (#194) — a
    /// thumb smaller than this stops being reliably grabbable.
    pub min_thumb_len: f32,
    /// Color of the outer ring drawn when the `ScrollArea` itself has
    /// keyboard focus (#390) — same token [`ButtonStyle::focus_ring_color`]
    /// uses across every variant, so a focused `ScrollArea` draws the same
    /// ring color a focused `Button` does.
    pub focus_ring_color: Color,
}

/// Concrete, resolved color swatch look-and-feel. Used by list rows and
/// material/family chips that need a tiny color sample.
#[derive(Debug, Clone, Copy, PartialEq)]
pub struct SwatchStyle {
    pub stroke: Color,
    pub stroke_width: f32,
    pub corner_radius: f32,
}

/// Rounded card chrome used by inspector rows, explorer rows, hint bars,
/// and every other boxed element that is not a full overlay panel. This is
/// the shadcn "Card" primitive in resolved form.
#[derive(Debug, Clone, Copy, PartialEq)]
pub struct CardStyle {
    pub fill: Color,
    pub stroke: Color,
    pub stroke_width: f32,
    pub corner_radius: f32,
    /// Elevation shadow (#415), `None` by default: `components::card` never
    /// pushed a `Shadow` primitive, by design, for its original list-row /
    /// inspector-row use. `None` here keeps every caller that resolves
    /// through [`WgpuTheme::card`]/[`WgpuTheme::card_selected`] visually
    /// unchanged. [`WgpuTheme::card_elevated`] is the one resolver that sets
    /// this, for the semantic shadcn `Card` node, which does always paint a
    /// `shadow-sm`-equivalent shadow.
    ///
    /// Two layers (#516), matching [`ThemeTokens::card_shadow`]'s own two
    /// CSS layers — `components::card::card` pushes one `Shadow` primitive
    /// per element, in array order.
    pub shadow: Option<[ShadowStyle; 2]>,
}

/// Chrome for an `Image` node (#196): just the rounded-corner clip radius —
/// an image's own pixels supply its fill, so there is no analogue of
/// [`CardStyle::fill`]/`stroke`. Reuses [`SpacingTokens::radius_card`]
/// rather than a dedicated token, the same "default surface chrome" radius
/// [`WgpuTheme::card_selected`] already shares with [`WgpuTheme::card`].
#[derive(Debug, Clone, Copy, PartialEq)]
pub struct ImageStyle {
    pub corner_radius: f32,
}

/// Badge look-and-feel variant, matching shadcn's six canonical
/// non-interactive badge variants 1:1. Product-specific signals (state
/// pills, role tags, tier markers) compose a badge in downstream crates;
/// they do not extend this enum.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
#[non_exhaustive]
pub enum BadgeVariant {
    Default,
    Destructive,
    Outline,
    Secondary,
    Ghost,
    Link,
}

/// Badge size. `Default` is ~22px tall (paired with body text); `Sm` is
/// ~14px for dense tables and list rows.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum BadgeSize {
    Default,
    Sm,
}

/// Concrete, resolved badge look-and-feel. Atoms (`components::badge`) take
/// `(variant, size)` and resolve through [`WgpuTheme::badge_style`]; this
/// struct is the cva-style output the atom paints from.
#[derive(Debug, Clone, Copy, PartialEq)]
pub struct BadgeStyle {
    pub fill: Color,
    pub stroke: Color,
    pub stroke_width: f32,
    pub label_color: Color,
    pub corner_radius: f32,
    pub padding: Insets,
    pub label_style: TextStyle,
}

/// Concrete, resolved tooltip bubble look-and-feel. Atoms
/// (`components::tooltip`) resolve this through [`WgpuTheme::tooltip_style`]
/// before painting. Reuses the `card_fill` / `card_border` tokens — a
/// tooltip is, visually, a small floating card — rather than introducing a
/// dedicated `tooltip_*` token pair; split them out if a distinct popover
/// palette is ever needed.
#[derive(Debug, Clone, Copy, PartialEq)]
pub struct TooltipStyle {
    pub fill: Color,
    pub stroke: Color,
    pub stroke_width: f32,
    pub label_color: Color,
    pub corner_radius: f32,
    pub padding: Insets,
    pub label_style: TextStyle,
}

/// Shared toast severity; WGPU resolves it to theme tokens.
pub use mikui_core::headless::toast::ToastVariant;

/// Concrete, resolved toast look-and-feel. Mirrors [`BadgeStyle`]'s shape:
/// `variant` picks the colour tokens, resolved through [`WgpuTheme::toast_style`].
#[derive(Debug, Clone, Copy, PartialEq)]
pub struct ToastStyle {
    pub fill: Color,
    pub stroke: Color,
    pub stroke_width: f32,
    pub label_color: Color,
    pub corner_radius: f32,
    pub padding: Insets,
    pub shadow: ShadowStyle,
    pub label_style: TextStyle,
}

/// Named geometry scale shared by [`WgpuTheme::light`] and
/// [`WgpuTheme::dark`] — unlike every color token, shadcn's spacing scale
/// (corner radii, hairline width, panel padding) does not vary between
/// light and dark mode.
const fn spacing_tokens() -> SpacingTokens {
    SpacingTokens {
        stroke_width_hairline: 1.0,
        radius_tight: 4.0,
        radius_compact: 6.0,
        radius_card: 8.0,
        radius_relaxed: 10.0,
        radius_swatch: 3.0,
        radius_panel: 14.0,
        padding_panel: 14.0,
        radius_panel_roomy: 16.0,
        padding_panel_roomy: 16.0,
        blur_radius_glass: 24.0,
        button_height: 36.0,
        button_padding_x: 16.0,
        button_label: TEXT_SM,
        button_label_sm: None,
        button_label_lg: None,
        button_label_icon: None,
        badge: BadgeSizeTokens {
            padding: Insets::symmetric(8.0, 2.0),
            label: BODY_TEXT,
        },
        badge_sm: BadgeSizeTokens {
            padding: Insets::symmetric(6.0, 1.0),
            label: FontMetrics {
                font_size_px: 10.0,
                line_height_px: 12.0,
            },
        },
        slider_thumb_diameter: 14.0,
        slider_hit_padding: 8.0,
        slider_value_label: BODY_TEXT,
        slider_value_label_gap: 4.0,
        input_height: 36.0,
    }
}

/// shadcn's real two-layer `Card` shadow (#415/#430/#507/#516), shared by
/// [`WgpuTheme::light`] and [`WgpuTheme::dark`] — the RGB channels below are
/// a light-theme-tuned literal only; [`WgpuTheme::card_elevated`] does not
/// paint them verbatim.
///
/// A literal black shadow is structurally invisible once `surface` itself is
/// already near-black (#442: the theoretical ceiling is `surface`'s own
/// near-zero level, no matter how opaque the shadow gets), so `card_elevated`
/// re-derives the actual hue from `surface`'s own luma each time
/// ([`elevation_shadow_color`]), reusing only `color.a`, `blur_radius`, and
/// `spread` from this token verbatim on [`WgpuTheme::dark`] — so the RGB
/// channels staying `0.0, 0.0, 0.0` here is only ever consumed for its alpha
/// there, not painted as literal black on a dark palette.
///
/// Two elements (#516), one per CSS layer of shadcn's real `shadow-sm`
/// (`crates/web/src/styles.css`'s own `.card` rule: `0 1px 3px 0 rgb(0 0 0 /
/// 0.1), 0 1px 2px -1px rgb(0 0 0 / 0.1)`) — #415/#430/#507 shipped only a
/// single-layer approximation (closer to Tailwind v4's weaker `shadow-xs`)
/// rather than the two literal CSS layers the live fixture's `Card` element
/// — and this crate's own `crates/web` DOM renderer — actually paint.
/// `render::shadow::shadow_vertices` threads a `Shadow`'s `spread` through
/// unclamped (#516) — needed for this second layer's literal `-1px` CSS
/// spread — and `components::card::card` loops `emit_shadow` once per
/// element instead of assuming exactly one shadow.
///
/// A real-Chrome byte-for-byte comparison (`examples/shadcn-parity`'s
/// `webgpu.html` vs. its `shadcn.html` DOM reference pane, same probe column
/// directly under the card's bottom edge, both themes, before vs. after
/// #516 — see [`WgpuTheme::card_elevated`]'s own doc for the full table and
/// methodology) confirms a real, previously-reported gap on light theme:
/// this renderer's card is a fraction of a pixel taller than the DOM
/// reference's own (its top and left edges land on the exact same row/
/// column as Chrome's, crisp and within a few bytes — only the bottom edge
/// sits ~0.6px lower, splitting the border's own analytic-AA fringe across
/// two rows there instead of one; a pre-existing sub-pixel sizing
/// difference, not something #516 touches), so naively comparing "row N
/// past the border" in each image is misleading. Estimating the border's
/// own (known, from the crisp top/left edges) contribution to that
/// straddled row and attributing the rest of the falloff band to the shadow
/// itself shows the pre-#516 single layer carried only about a third of
/// Chrome's real shadow-sm density — genuinely too faint, matching the
/// issue's original report — and this literal two-layer implementation
/// brings it to roughly 80-85%. On the dark palette, before and after are
/// byte-identical at this probe (confirmed, not assumed): the derived
/// white-overlay alpha is so tiny against the near-black `surface` that
/// doubling it per layer still rounds to the same 8-bit value (#442/#464's
/// own pre-existing readback floor, out of #516's scope).
fn card_shadow_tokens() -> [ShadowStyle; 2] {
    // #1270: the CSS numbers live in `mikui-style`'s Card recipe; this only
    // maps its plain data onto this renderer's token type.
    mikui_style::card().shadow.map(|layer| ShadowStyle {
        color: Color::rgba(
            layer.color[0],
            layer.color[1],
            layer.color[2],
            layer.color[3],
        ),
        blur_radius: layer.blur,
        spread: layer.spread,
        offset_x: layer.offset_x,
        offset_y: layer.offset_y,
    })
}

/// Floating panel/sheet/toast elevation shadow (#507), shared by
/// [`WgpuTheme::light`] and [`WgpuTheme::dark`] — a symmetric halo,
/// deliberately distinct from [`card_shadow_tokens`]'s directional one.
fn floating_shadow_tokens(color: Color) -> ShadowStyle {
    ShadowStyle {
        color,
        blur_radius: 24.0,
        spread: 0.0,
        offset_x: 0.0,
        offset_y: 0.0,
    }
}

impl Default for WgpuTheme {
    /// shadcn/ui's own light-first convention (#549) — see [`WgpuTheme::light`].
    fn default() -> Self {
        Self::light()
    }
}

impl WgpuTheme {
    /// Apply the blue accent pair while preserving the host surface.
    pub fn with_blue_accent(mut self, dark: bool) -> Self {
        let colors = ColorTokens::blue(dark);
        self.tokens.primary = oklch_to_color(colors.primary);
        self.tokens.primary_foreground = oklch_to_color(colors.primary_foreground);
        self.tokens.secondary = oklch_to_color(colors.secondary);
        self.tokens.secondary_foreground = oklch_to_color(colors.secondary_foreground);
        let t = &mut self.tokens;
        t.button_default_idle_fill = t.primary;
        t.button_default_idle_label = t.primary_foreground;
        t.button_default_active_fill = t.primary.multiply_alpha(0.9);
        t.button_default_active_label = t.primary_foreground;
        t.button_secondary_idle_fill = t.secondary;
        self
    }

    /// Apply the optional DOM semantic contrast colors to this theme (#204).
    /// Keeps authored geometry, typography and unsupported material colors.
    /// State alpha/compositing remains backend-owned; this is not a blanket
    /// contrast guarantee for arbitrary controls, opacity or backdrops.
    pub fn with_high_contrast(mut self) -> Self {
        let color = |name| {
            let (_, rgb) = mikui_style::HIGH_CONTRAST_COLORS
                .iter()
                .find(|(key, _)| *key == name)
                .expect("shared contrast token");
            Color::rgba(
                rgb[0] as f32 / 255.0,
                rgb[1] as f32 / 255.0,
                rgb[2] as f32 / 255.0,
                1.0,
            )
        };
        let t = &mut self.tokens;
        t.surface = color("background");
        t.surface_foreground = color("foreground");
        t.body_foreground = color("foreground");
        t.card_fill = color("card");
        t.popover_colors = Some((color("popover"), color("popover-foreground")));
        t.card_border = color("border");
        t.primary = color("primary");
        t.primary_foreground = color("primary-foreground");
        t.primary_ring = color("ring");
        t.muted = color("muted");
        t.muted_foreground = color("muted-foreground");
        t.border = color("border");
        t.input = color("input");
        t.input_focus_stroke = color("ring");
        t.input_selection_fill = color("primary");
        t.secondary = color("secondary");
        t.secondary_foreground = color("secondary-foreground");
        t.accent = color("accent");
        t.accent_foreground = color("accent-foreground");
        t.destructive = color("destructive");
        t.destructive_foreground = color("destructive-foreground");
        t.button_default_idle_fill = color("primary");
        t.button_default_idle_label = color("primary-foreground");
        t.button_default_active_label = color("primary-foreground");
        t.button_secondary_idle_fill = color("secondary");
        t.button_ghost_idle_fill = color("background");
        t.button_ghost_active_fill = color("secondary");
        t.caption_on_primary = color("primary-foreground");
        t.card_selected_fill = color("muted");
        t.surface_sunken = color("background");
        t.button_default_active_fill = t.primary.multiply_alpha(0.9);
        // Transparent inputs expose the opaque app/card background. Outline
        // hover uses accent + its matching foreground, independent of OS mode.
        t.input_idle_fill_opacity = 0.0;
        // The ordinary light invalid halo's 20% alpha would fall below 3:1
        // on black. Reuse the DOM recipe's opaque-focus policy for this token.
        t.input_invalid_focus_ring_alpha = 1.0;
        self
    }
}

impl WgpuTheme {
    /// shadcn/ui's real dark-mode palette (`examples/shadcn-parity/
    /// tokens.css`'s `.dark` block) — explicit opt-in as of #549, now that
    /// [`Self::light`] is the library default. The shadcn-mapped tokens
    /// below are converted from [`mikui_style::ColorTokens::dark`]'s oklch
    /// catalog via this module's own `oklch_to_color` rather than
    /// hand-picked literals;
    /// each one's *alpha* is still this backend's own pre-#366 translucency
    /// choice where it diverges from the catalog's own (a HUD-style-
    /// overlay-panel decision, orthogonal to hue/lightness, preserved
    /// verbatim by #549 rather than re-tuned) — noted per field below.
    /// Tokens with no shadcn CSS-variable analogue (the `button_*`
    /// composite fills, `card_selected_fill`, `surface_sunken`,
    /// `scrollbar_track`, `glass_*`, `caption_on_primary`, …) keep their
    /// original hand-picked values, unchanged by #549.
    pub fn dark() -> Self {
        let colors = ColorTokens::dark();
        let primary = oklch_to_color(colors.primary);
        let primary_foreground = oklch_to_color(colors.primary_foreground);
        let primary_ring = oklch_to_color(colors.ring);
        let surface = oklch_to_color(colors.background).with_alpha(0.9);
        // Convert the display-space white alpha for linear blending and
        // compensate for the shadow renderer's 0.6 opacity multiplier.
        let white = Color::rgba(1.0, 1.0, 1.0, 1.0);
        let halo_alpha = (linear_alpha_for_srgb_blend(white, surface, 0.09) / 0.6).min(1.0);
        let tokens = ThemeTokens {
            primary,
            primary_foreground,
            primary_ring, // --ring
            muted: oklch_to_color(colors.muted),
            muted_foreground: oklch_to_color(colors.muted_foreground),
            // --background: alpha kept at this backend's own 0.9 (a
            // HUD-style overlay-panel translucency, not shadcn's opaque 1.0).
            surface,
            surface_foreground: oklch_to_color(colors.foreground),
            // --border: the catalog's own 10%. This is the CSS value; a
            // `BlendSpace::Linear` paint site corrects it against its real
            // backdrop (`stroke_for_blend_space`) instead of baking a linear
            // alpha in here, because the web canvas draws on
            // `BlendSpace::SrgbDirect` and needs the CSS value (#1240).
            border: oklch_to_color(colors.border),
            destructive: oklch_to_color(colors.destructive), // --destructive
            // shadcn's Button destructive variant hardcodes its label to
            // `text-white` (no `--destructive-foreground` CSS variable in
            // the pinned theme) — matched literally here, same on `light()`.
            destructive_foreground: Color::rgba(1.0, 1.0, 1.0, 1.0),
            // --secondary: alpha kept at this backend's own 0.96. The label
            // is text, so it keeps the catalog's own alpha (#1240).
            secondary: oklch_to_color(colors.secondary).with_alpha(0.96),
            secondary_foreground: oklch_to_color(colors.secondary_foreground),
            // #509: pinned dark `--accent`/`--accent-foreground` are the
            // exact same oklch numbers as `--secondary`/
            // `--secondary-foreground` (tokens.css's `.dark` block) — not
            // derived from them at resolve time, just the same catalog
            // values converted independently. Alpha kept at 0.96 too.
            accent: oklch_to_color(colors.accent).with_alpha(0.96),
            accent_foreground: oklch_to_color(colors.accent_foreground),
            success: Color::rgba(0.36, 0.74, 0.45, 0.96),
            success_foreground: Color::rgba(0.05, 0.18, 0.09, 1.0),
            warning: Color::rgba(0.95, 0.74, 0.30, 0.96),
            warning_foreground: Color::rgba(0.20, 0.13, 0.04, 1.0),
            // --card: alpha kept at this backend's own 0.92.
            popover_colors: None,
            card_fill: oklch_to_color(colors.card).with_alpha(0.92),
            // --border (#1240): the card edge is the shared border token, not a
            // hand literal; its 10% alpha is corrected at the paint site.
            card_border: oklch_to_color(colors.border),
            body_foreground: oklch_to_color(colors.foreground),
            // #522: equals `primary`/`primary_foreground` — real shadcn
            // dark-mode `bg-primary`/`text-primary-foreground`.
            button_default_idle_fill: primary,
            button_default_idle_label: primary_foreground,
            // #522: `idle_fill` at shadcn's `hover:bg-primary/90` alpha —
            // same color, 90% opaque, label unchanged (shadcn's hover state
            // never recolors the label).
            button_default_active_fill: primary.multiply_alpha(0.9),
            button_default_active_label: primary_foreground,
            button_secondary_idle_fill: Color::rgba(0.15, 0.15, 0.15, 0.95),
            button_ghost_idle_fill: Color::rgba(0.16, 0.16, 0.16, 0.96),
            button_ghost_active_fill: Color::rgba(0.22, 0.22, 0.22, 0.96),
            caption_on_primary: Color::rgba(0.10, 0.10, 0.10, 1.0),
            card_selected_fill: Color::rgba(0.1767, 0.1767, 0.1767, 0.96),
            // --input: alpha matches the catalog's own 15% exactly, no
            // override needed.
            input: oklch_to_color(colors.input),
            input_idle_fill_opacity: 1.0, // dark mode: shadcn's `dark:bg-input/30` applies
            // #520: equals `primary_ring` — real shadcn dark-mode
            // `focus-visible:border-ring`.
            input_focus_stroke: primary_ring,
            // #471: matches `primary`'s own value.
            input_selection_fill: primary,
            // #480: shadcn's dark-mode `dark:aria-invalid:ring-destructive/40`.
            input_invalid_focus_ring_alpha: 0.4,
            surface_sunken: Color::rgba(0.0633, 0.0633, 0.0633, 0.96),
            // #426: real shadcn's track wrapper carries no background class
            // at all (fully transparent).
            scrollbar_track: Color::TRANSPARENT,
            swatch_stroke: Color::rgba(0.0, 0.0, 0.0, 0.35),
            backdrop: Color::rgba(0.0, 0.0, 0.0, 0.55),
            glass_tint: Color::rgba(0.0433, 0.0433, 0.0433, 0.42),
            // Fully opaque (#251 review): this is the "reduce transparency"
            // / low-quality accessibility fallback — background content
            // must not remain visible through it. `glass_tint` above is the
            // one translucent token; this one never is.
            glass_solid_fill: Color::rgba(0.0933, 0.0933, 0.0933, 1.0),
            shadow: floating_shadow_tokens(white.with_alpha(halo_alpha)),
            card_shadow: card_shadow_tokens(),
            spacing: spacing_tokens(),
        };
        Self { tokens }
    }

    /// shadcn/ui's real light-mode palette (`examples/shadcn-parity/
    /// tokens.css`'s `:root` block) — the library default as of #549
    /// (matching shadcn's own light-first convention, and
    /// `examples/shadcn-parity`'s own `theme_for(None)`, which already
    /// dispatched to a light palette before this crate had a first-class
    /// light constructor of its own). The shadcn-mapped tokens below are
    /// converted from [`mikui_style::ColorTokens::light`] via this module's
    /// own `oklch_to_color` at the catalog's own alpha, with no backend
    /// override — unlike dark mode, shadcn's light-mode `--border`/
    /// `--input` carry no translucency at all. Tokens with no shadcn
    /// CSS-variable analogue reuse the same hand-picked values
    /// `examples/shadcn-parity`'s pre-#549 `light_theme()` shipped, except
    /// `glass_tint`/`glass_solid_fill` — that pre-#549 fixture never set
    /// either (silently inheriting whatever `WgpuTheme::default()` was,
    /// then always dark), so copying them verbatim here would have kept
    /// the dark glass panel's near-black tone under the *light* theme too,
    /// unreadable against light mode's own near-black text. Given its own
    /// light-compatible tone instead (see that field's own comment below).
    /// `caption_on_primary` is the same shape of bug (a flat hand literal,
    /// correct against `dark()`'s own near-white `primary` but not against
    /// this constructor's near-black one) — see its own field comment.
    pub fn light() -> Self {
        let colors = ColorTokens::light();
        let primary = oklch_to_color(colors.primary);
        let primary_foreground = oklch_to_color(colors.primary_foreground);
        let primary_ring = oklch_to_color(colors.ring);
        let surface_foreground = oklch_to_color(colors.foreground);
        let tokens = ThemeTokens {
            primary,
            primary_foreground,
            primary_ring, // --ring
            muted: oklch_to_color(colors.muted),
            muted_foreground: oklch_to_color(colors.muted_foreground),
            surface: oklch_to_color(colors.background),
            surface_foreground,
            border: oklch_to_color(colors.border),
            destructive: oklch_to_color(colors.destructive),
            // shadcn's Button destructive variant hardcodes its label to
            // `text-white` — matched literally here, same on `dark()`.
            destructive_foreground: Color::rgba(1.0, 1.0, 1.0, 1.0),
            secondary: oklch_to_color(colors.secondary),
            secondary_foreground: oklch_to_color(colors.secondary_foreground),
            accent: oklch_to_color(colors.accent),
            accent_foreground: oklch_to_color(colors.accent_foreground),
            success: Color::rgba(0.36, 0.74, 0.45, 0.96),
            success_foreground: Color::rgba(0.05, 0.18, 0.09, 1.0),
            warning: Color::rgba(0.95, 0.74, 0.30, 0.96),
            warning_foreground: Color::rgba(0.20, 0.13, 0.04, 1.0),
            popover_colors: None,
            card_fill: oklch_to_color(colors.card),
            // --border (#1240): opaque in the light palette. The old
            // `rgba(0,0,0,0.12)` literal blended in linear light to #f1f1f1.
            card_border: oklch_to_color(colors.border),
            body_foreground: surface_foreground,
            // #522: equals `primary`/`primary_foreground` — real shadcn
            // light-mode `bg-primary`/`text-primary-foreground` (a
            // near-black fill with a near-white label).
            button_default_idle_fill: primary,
            button_default_idle_label: primary_foreground,
            button_default_active_fill: primary.multiply_alpha(0.9),
            button_default_active_label: primary_foreground,
            button_secondary_idle_fill: Color::rgba(0.93, 0.93, 0.92, 1.0),
            button_ghost_idle_fill: Color::rgba(0.93, 0.93, 0.92, 0.0),
            button_ghost_active_fill: Color::rgba(0.88, 0.88, 0.87, 1.0),
            // #549 follow-up review: `dark()`'s near-black
            // `Color::rgba(0.10, 0.10, 0.10, 1.0)` literal contrasts with
            // its own near-white `primary`, but copied unchanged here it
            // read as near-black-on-near-black (this constructor's
            // `primary` is near-black) — effectively invisible. Derived
            // from `primary_foreground` (the token that already exists
            // specifically to contrast with `primary`) instead of a second
            // hand-picked literal.
            caption_on_primary: primary_foreground,
            card_selected_fill: Color::rgba(0.90, 0.90, 0.89, 1.0),
            input: oklch_to_color(colors.input),
            // shadcn's `bg-transparent dark:bg-input/30` recipe is
            // dark-mode-only — light mode's idle input background stays
            // fully transparent rather than a lighter tint.
            input_idle_fill_opacity: 0.0,
            input_focus_stroke: primary_ring,
            // #471/#504: real shadcn's light-mode selection recipe
            // (`selection:bg-primary`) is `--primary` itself (near-black),
            // not a mid-gray ring color.
            input_selection_fill: primary,
            // shadcn's light-mode `aria-invalid:ring-destructive/20`.
            input_invalid_focus_ring_alpha: 0.2,
            surface_sunken: Color::rgba(0.95, 0.95, 0.94, 1.0),
            scrollbar_track: Color::TRANSPARENT,
            swatch_stroke: Color::rgba(0.0, 0.0, 0.0, 0.35),
            backdrop: Color::rgba(0.0, 0.0, 0.0, 0.55),
            // #549 fix: `dark()`'s `glass_tint`/`glass_solid_fill` are a
            // near-black frost — carried over unchanged here pre-fix, this
            // made `GlassMode::Solid`'s opaque fallback (and the frosted
            // tint) near-black under the *light* theme too, almost
            // unreadable against `body_foreground`'s now-near-black text
            // (e.g. `host-embed-wgpu`'s pause/settings overlay, which uses
            // the library default). Light-mode glass gets its own
            // light-compatible tone instead, mirroring `surface_sunken`'s
            // neutral-panel lightness.
            glass_tint: Color::rgba(0.95, 0.95, 0.94, 0.42),
            glass_solid_fill: Color::rgba(0.97, 0.97, 0.96, 1.0),
            shadow: floating_shadow_tokens(Color::rgba(0.0, 0.0, 0.0, 0.38)),
            card_shadow: card_shadow_tokens(),
            spacing: spacing_tokens(),
        };
        Self { tokens }
    }
}

impl WgpuTheme {
    /// Compact panel chrome (`radius_panel` / `padding_panel` — 14px by
    /// default): the baseline used by `info_list` / `titled_panel` call
    /// sites that want a tighter chrome than [`Self::panel_style`]'s
    /// roomier 16px preset. Both derive live from `self.tokens`.
    pub fn panel_compact(&self) -> PanelStyle {
        PanelStyle {
            fill: self.tokens.surface,
            stroke: Stroke {
                color: self.tokens.border,
                width: self.tokens.spacing.stroke_width_hairline,
            },
            shadow: self.tokens.shadow,
            corner_radius: self.tokens.spacing.radius_panel,
            padding: Insets::all(self.tokens.spacing.padding_panel),
        }
    }

    /// Heading-ladder text style (used as the panel title). Derives live
    /// from `self.tokens` — see the [`WgpuTheme`] doc comment.
    pub fn title_style(&self) -> TextStyle {
        TextStyle {
            base_direction: Default::default(),
            font: FontFaceId(0),
            font_size_px: 15.0,
            line_height_px: 20.0,
            color: self.tokens.surface_foreground,
            align: TextAlign::Start,
            weight: FontWeight::Regular,
        }
    }

    /// Default paragraph body text style. Derives live from `self.tokens`
    /// — see the [`WgpuTheme`] doc comment.
    pub fn body_style(&self) -> TextStyle {
        TextStyle {
            base_direction: Default::default(),
            font: FontFaceId(0),
            font_size_px: BODY_TEXT.font_size_px,
            line_height_px: BODY_TEXT.line_height_px,
            // The token's own alpha (#1240): a 0.92 multiplier on top blends
            // in linear light on a native target (`#0a0a0a` -> `#515151`).
            color: self.tokens.body_foreground,
            align: TextAlign::Start,
            weight: FontWeight::Regular,
        }
    }

    /// Baseline panel chrome (inspector, explorer, hint bar, toolbar, and
    /// other surface containers). Callers override padding / corner_radius as
    /// needed.
    pub fn panel_style(&self) -> PanelStyle {
        PanelStyle {
            fill: self.tokens.surface,
            stroke: Stroke {
                color: self.tokens.border,
                width: self.tokens.spacing.stroke_width_hairline,
            },
            shadow: self.tokens.shadow,
            corner_radius: self.tokens.spacing.radius_panel_roomy,
            padding: Insets::all(self.tokens.spacing.padding_panel_roomy),
        }
    }

    /// Glass panel/sheet chrome (#187) — same geometry as [`Self::panel_style`]
    /// (roomy radius/padding), with the tint + opaque-fallback tokens a
    /// [`GlassMode`] choice between.
    /// Use [`crate::components::glass_panel_with_exterior_halo`] to keep
    /// the built-in dark theme's halo out of the backdrop blur.
    pub fn glass_panel_style(&self) -> GlassStyle {
        GlassStyle {
            tint: self.tokens.glass_tint,
            solid_fill: self.tokens.glass_solid_fill,
            stroke: Stroke {
                color: self.tokens.border,
                width: self.tokens.spacing.stroke_width_hairline,
            },
            shadow: self.tokens.shadow,
            corner_radius: self.tokens.spacing.radius_panel_roomy,
            padding: Insets::all(self.tokens.spacing.padding_panel_roomy),
            blur_radius: self.tokens.spacing.blur_radius_glass,
        }
    }

    /// Rounded card chrome used for list rows and inline boxes. This is the
    /// shadcn "Card" primitive.
    pub fn card(&self) -> CardStyle {
        CardStyle {
            fill: self.tokens.card_fill,
            stroke: self.tokens.card_border,
            stroke_width: self.tokens.spacing.stroke_width_hairline,
            corner_radius: self.tokens.spacing.radius_card,
            shadow: None,
        }
    }

    /// Shadcn-equivalent "real card" chrome (#415): same geometry as
    /// [`Self::card`], plus the `shadow-sm`-equivalent elevation shadow a
    /// real shadcn `Card` always paints. Used by the [`crate::walker`]'s
    /// `NodeKind::Card` renderer — the semantic Card node
    /// `examples/shadcn-parity`'s canvas pane builds its fixture from — not
    /// by [`Self::card`]'s own list-row / inspector-row callers, which stay
    /// flat.
    ///
    /// #442: each layer's actual color is re-derived from
    /// `self.tokens.surface`'s own luma every call (see
    /// `elevation_shadow_color`) rather than painted straight from
    /// `tokens.card_shadow[_].color` — a single hardcoded hue cannot be
    /// right for both a light and a dark surface. Each layer's own
    /// `color.a`, `blur_radius`, `spread`, and offset are still the real
    /// per-theme knobs (#516: two layers, matching shadcn's real two-layer
    /// `shadow-sm` — see [`ThemeTokens::card_shadow`]'s own doc).
    ///
    /// #516's own real-Chrome byte table (`examples/shadcn-parity`'s
    /// `webgpu.html` vs. `shadcn.html`, headless Chrome, `--force-color-
    /// profile=srgb`, 900x700 viewport):
    ///
    /// | probe | shadcn (Chrome) | wgpu before #516 | wgpu after #516 |
    /// |-----|-----------------|-------------------|-------------------|
    /// | top edge, border row | 229 | 225 | 225 |
    /// | left edge, border col | 229 | 224 | 224 |
    /// | bottom edge +0 (border row) | 229 | 244 | 244 |
    /// | bottom edge +1 | 233 | 232 | 227 |
    /// | bottom edge +2 | 245 | 249 | 239 |
    /// | bottom edge +3 | 252 | 253 | 250 |
    /// | bottom edge +4 | 254 | 255 | 255 |
    /// | bottom edge +5 | 255 | 255 | 255 |
    /// | dark bottom +0 (border row) | 46 | 28 | 28 |
    /// | dark bottom +1 (still border AA, same split as light) | 8 | 30 | 30 |
    /// | dark bottom +2 | 8 | 10 | 10 |
    /// | dark bottom +3 | 9 | 10 | 10 |
    /// | dark bottom +4 | 9 | 10 | 10 |
    ///
    /// Top and left edges land on the exact same pixel row/column as
    /// Chrome's, crisp (one row/column, not split) and within a few bytes
    /// — so there's no general card-wide offset. Only the bottom edge sits
    /// ~0.6px lower (this renderer's card is a fraction of a
    /// pixel taller than the DOM reference's own — a pre-existing sub-pixel
    /// sizing difference, not something this change touches), which splits
    /// the border's own analytic-AA fringe across two rows there (`+0`
    /// reading `244`, a blend of card fill and border, then `+1` the rest)
    /// instead of Chrome's one crisp row. That makes a literal row-by-row
    /// comparison of the bottom-edge *shadow* rows misleading on its own:
    /// summing the whole bottom-edge falloff band as printed (`+0..+5`)
    /// gives 62 (Chrome) / 42 (before) / 60 (after), but that sum still
    /// includes each image's own border contribution, which isn't equal
    /// (Chrome's crisp border reads `229`, this renderer's reads `224`-
    /// `225` at the uncontaminated top/left edges — about 4-5 bytes
    /// darker). Subtracting that known border darkness from each sum
    /// (`26` for Chrome, `~30` for this renderer) isolates the
    /// shadow-only contribution: `36` (Chrome) vs. `~12` (before, about a
    /// third of Chrome's density — genuinely too faint, matching this
    /// issue's original report) vs. `~30` (after, roughly 80-85% of
    /// Chrome's). Dark theme: `+0`/`+1` carry the same border-height
    /// straddle as light theme (the `30` at `+1` is mostly border AA, not
    /// the white overlay — don't read it as the overlay's own strength);
    /// the only claim that matters here is that before and after are
    /// byte-identical at every one of these rows (the derived
    /// white-overlay alpha against a near-black `surface` rounds to the
    /// same 8-bit value either way, regardless of border contamination);
    /// the real Chrome dark render
    /// diverges in *direction* too (a black shadow still reads a hair
    /// darker than its near-black background, where this renderer's #442
    /// tonal-elevation design intentionally substitutes a lighter overlay
    /// instead) — a pre-existing, documented #442/#464 architectural
    /// divergence and 8-bit floor, not something #516 touches or should
    /// fix.
    ///
    /// #516's reopened-comment follow-up (falloff *depth*, not magnitude):
    /// a fresh real-Chrome measurement on the *browser canvas specifically*
    /// (`examples/shadcn-parity/webgpu.html`, headless Chrome's own
    /// `--screenshot`, 1280-wide light-theme viewport, device-pixel-ratio
    /// 1 — not the native offscreen Lavapipe harness this crate's own
    /// `card_shadow_vector_gpu` GPU tests run on, which blends in this
    /// renderer's documented *linear* space rather than the real canvas's
    /// sRGB one) confirmed the reopened report: at the card's bottom edge,
    /// `Δ = background − sample` for the border row (`y+0`) and the five
    /// rows below it —
    ///
    /// | offset | shadcn (Chrome) | wgpu, `blur_extent = blur_radius * 0.35` | wgpu, `* 0.7` |
    /// |-----|-----|-----|-----|
    /// | y+0 (border row) | 26 | 31 | 31 |
    /// | y+1 | 24 | 21 | 23 |
    /// | y+2 | 12 | 8 | 12 |
    /// | y+3 | 4 | 0 | 5 |
    /// | y+4 | 1 | 0 | 1 |
    /// | y+5 | 0 | 0 | 0 |
    ///
    /// — reproduced at three separate probe columns (card center and both
    /// edges, all away from any corner arc), agreeing to the byte. `y+0`/
    /// `y+1` are the border's own row (per the table above, the border's
    /// AA fringe splits across two rows here but not in Chrome's crisp
    /// one), not part of the shadow's own falloff, so they're expected to
    /// differ regardless of `blur_extent`. From `y+2` on, `* 0.35` fully
    /// decays to background by `y+3` while shadcn's own reference is still
    /// measurably non-zero through `y+4` — the shadow doesn't reach as
    /// *far*, reading flatter/harder-edged than Chrome's; the gap widens
    /// with distance (`y+1` is only a few bytes off, `y+3`/`y+4` are a
    /// full zero where shadcn's own reference still isn't), the signature
    /// of a falloff *extent* bug rather than a uniform density one.
    /// `* 0.7` (not CSS's own blur-to-sigma rule
    /// of thumb, `blur_radius / 2`, which was tried first and undershot at
    /// `y+3`/`y+4`) is the value that closes this gap on the real canvas:
    /// `y+2` through `y+5` all land within a byte of shadcn's own reference.
    /// `color.a * 0.6` (the density fudge) needed no change — the near-edge
    /// density already tracked shadcn's closely at every factor tried, so
    /// retuning it alongside `blur_extent` would have overshot. See
    /// `render::shadow::shadow_vertices`'s own `blur_extent` doc for where
    /// this conversion actually lives.
    pub fn card_elevated(&self) -> CardStyle {
        let card_shadow = self.tokens.card_shadow.map(|layer| ShadowStyle {
            color: elevation_shadow_color(self.tokens.surface, layer.color.a),
            ..layer
        });
        CardStyle {
            // #1270: the Card's radius is the recipe's (`rounded-xl`), not
            // `SpacingTokens::radius_card`, which list rows, images, inputs
            // and scroll areas share. The shadow stays a theme token
            // (`card_shadow`, defaulted from the same recipe) so a custom
            // theme can still override it.
            corner_radius: mikui_style::card().radius,
            shadow: Some(card_shadow),
            ..self.card()
        }
    }

    /// Default `Image` chrome (#196) — see [`ImageStyle`]'s docs for why
    /// this reuses [`SpacingTokens::radius_card`].
    pub fn image(&self) -> ImageStyle {
        ImageStyle {
            corner_radius: self.tokens.spacing.radius_card,
        }
    }

    /// `ScrollArea` container chrome (#505): shadcn's reference `ScrollArea`
    /// paints only a `rounded-md` border inherited from its parent — no
    /// background of its own, unlike [`Self::card`]'s opaque-ish
    /// `card_fill`. Reuses [`Self::card`]'s border token/width/radius (the
    /// same "default surface chrome" convention [`Self::image`]/
    /// [`Self::card_selected`] already share) so a `ScrollArea`'s rounding
    /// and stroke always match a sibling `Card`'s exactly, with
    /// `fill: Color::TRANSPARENT` standing in for "no paint" (see
    /// [`Color::TRANSPARENT`]'s own doc) so whatever sits behind the box —
    /// typically its own scrolled content — still shows through.
    pub fn scroll_area_container(&self) -> CardStyle {
        CardStyle {
            fill: Color::TRANSPARENT,
            ..self.card()
        }
    }

    /// Selected variant of [`Self::card`] — brighter fill and border so the
    /// row reads as picked.
    pub fn card_selected(&self) -> CardStyle {
        CardStyle {
            fill: self.tokens.card_selected_fill,
            stroke: self.tokens.border.multiply_alpha(3.4),
            stroke_width: self.tokens.spacing.stroke_width_hairline,
            corner_radius: self.tokens.spacing.radius_card,
            shadow: None,
        }
    }

    /// Default slider look. A "primary"-tinted fill bar on a dark track.
    pub fn slider(&self) -> SliderStyle {
        SliderStyle {
            track_fill: self.tokens.surface_sunken,
            track_stroke: self.tokens.border.with_alpha(0.18),
            track_stroke_width: self.tokens.spacing.stroke_width_hairline,
            track_corner_radius: self.tokens.spacing.radius_tight,
            filled_fill: self.tokens.primary.with_alpha(0.88),
            thumb_fill: self.tokens.primary_ring,
            thumb_stroke: self.tokens.surface,
            thumb_diameter: self.tokens.spacing.slider_thumb_diameter,
            hit_padding: self.tokens.spacing.slider_hit_padding,
            value_label_style: TextStyle {
                font_size_px: self.tokens.spacing.slider_value_label.font_size_px,
                line_height_px: self.tokens.spacing.slider_value_label.line_height_px,
                align: TextAlign::Center,
                color: self.tokens.surface_foreground,
                ..self.body_style()
            },
            value_label_gap: self.tokens.spacing.slider_value_label_gap,
        }
    }

    /// AppTree sliders use the semantic track, primary and surface colors.
    /// Keep the host widget's authored palette and metrics independent.
    pub(crate) fn retained_slider(&self) -> SliderStyle {
        let t = &self.tokens;
        SliderStyle {
            track_fill: t.muted,
            track_stroke: t.border,
            filled_fill: t.primary,
            thumb_fill: t.surface.with_alpha(1.0),
            thumb_stroke: t.primary,
            // Include the one-pixel primary border on both sides of the
            // thumb. The default 14px face occupies a 16px border box.
            thumb_diameter: t.spacing.slider_thumb_diameter + 2.0,
            ..self.slider()
        }
    }

    pub(crate) fn slider_height(&self) -> f32 {
        (crate::components::SLIDER_TRACK_HEIGHT_PX + self.tokens.spacing.slider_hit_padding * 2.0)
            .max(
                self.retained_slider().thumb_diameter
                    + 2.0 * crate::components::FOCUS_RING_HALO_WIDTH_PX,
            )
    }

    /// The Switch at its default size.
    pub fn toggle(&self) -> ToggleStyle {
        self.toggle_sized(SwitchSize::Default)
    }

    /// The Switch at `size`, with the measured metrics and this theme's
    /// tokens.
    pub fn toggle_sized(&self, size: SwitchSize) -> ToggleStyle {
        use mikui_style::measured::shadcn_nova::switch as measured;

        let size = match size {
            SwitchSize::Default => measured::Size::Default,
            SwitchSize::Sm => measured::Size::Sm,
        };
        let paint = |paint| crate::walker::preformatted::color(paint, self);
        let ring = |invalid, focus| {
            let shadows = measured::root_shadows(invalid, focus);
            shadows.first().map_or((Color::TRANSPARENT, 0.0), |ring| {
                (paint(ring.color), ring.spread)
            })
        };
        let (focus_ring, ring_width) = ring(false, true);
        let border = measured::ROOT_BORDER_WIDTH;
        // The measured insets are from inside the border.
        let hit = measured::HIT_AREA_INSET;
        ToggleStyle {
            off_fill: paint(measured::root_fill(false)),
            on_fill: paint(measured::root_fill(true)),
            track_stroke: paint(measured::root_border_color(false, false)),
            focus_stroke: paint(measured::root_border_color(false, true)),
            invalid_stroke: paint(measured::root_border_color(true, false)),
            track_stroke_width: border,
            off_thumb_fill: paint(measured::thumb_fill(false)),
            on_thumb_fill: paint(measured::thumb_fill(true)),
            focus_ring,
            invalid_ring: ring(true, false).0,
            ring_width,
            width: measured::root_width(size),
            height: measured::root_height(size),
            thumb_size: measured::thumb_width(size),
            hit_outset: Insets {
                left: -hit.left - border,
                top: -hit.top - border,
                right: -hit.right - border,
                bottom: -hit.bottom - border,
            },
            disabled_opacity: measured::root_opacity(true),
            label_style: self.body_style(),
            label_gap: crate::components::TOGGLE_LABEL_GAP_PX,
        }
    }

    /// Default checkbox look: a recessed-sunken idle box (matching
    /// `toggle()`'s own idle-track tone), a primary-tinted fill once
    /// checked, with the inner indicator painted in `primary_foreground`.
    pub fn checkbox(&self) -> CheckboxStyle {
        CheckboxStyle {
            idle_fill: self.tokens.surface_sunken,
            checked_fill: self.tokens.primary.with_alpha(0.9),
            border: self.tokens.border.with_alpha(0.4),
            border_width: self.tokens.spacing.stroke_width_hairline,
            corner_radius: self.tokens.spacing.radius_tight,
            indicator_fill: self.tokens.primary_foreground,
            hit_padding: 6.0,
        }
    }

    /// Default radio-group look: an unfilled ring per option, a
    /// primary-tinted dot once selected — see [`RadioGroupStyle`]'s own
    /// doc for why the ring itself never fills, unlike [`Self::checkbox`].
    pub fn radio_group(&self) -> RadioGroupStyle {
        RadioGroupStyle {
            ring_fill: self.tokens.surface_sunken,
            border: self.tokens.border.with_alpha(0.4),
            border_width: self.tokens.spacing.stroke_width_hairline,
            indicator_diameter: 16.0,
            indicator_fill: self.tokens.primary.with_alpha(0.9),
            row_height: crate::components::RADIO_GROUP_ROW_HEIGHT_PX,
            label_gap: 8.0,
            label_style: self.body_style(),
        }
    }

    /// Default segmented-select look: one continuous pill track, a sliding
    /// primary-tinted highlight behind the selected segment.
    pub fn segmented_select(&self) -> SegmentedStyle {
        SegmentedStyle {
            track_fill: self.tokens.surface_sunken,
            track_stroke: self.tokens.border.with_alpha(0.18),
            track_stroke_width: self.tokens.spacing.stroke_width_hairline,
            track_corner_radius: self.tokens.spacing.radius_compact,
            highlight_fill: self.tokens.primary.with_alpha(0.88),
            highlight_inset: 3.0,
            segment_corner_radius: self.tokens.spacing.radius_tight,
            label_idle: self.tokens.muted_foreground.with_alpha(0.85),
            label_active: self.tokens.primary_foreground,
            label_style: self.body_style(),
        }
    }

    /// Default `Tabs` bar look (#581): same track-plus-sliding-highlight
    /// shape as [`Self::segmented_select`] — both widgets reuse
    /// `crate::components::segmented_select`'s paint pass — but a
    /// distinct palette: real shadcn/Radix `TabsList` sits on a *muted*
    /// track and lifts the active trigger onto `--background` with no
    /// primary tint at all (`crates/web/styles.css`'s own `.tabs-list`/
    /// `.tabs-trigger-active` rule carries the same split), unlike
    /// `ToggleGroup`'s flat, background-less track with a primary-tinted
    /// active segment `segmented_select` paints.
    pub fn tabs_list(&self) -> SegmentedStyle {
        SegmentedStyle {
            track_fill: self.tokens.muted,
            track_stroke: Color::TRANSPARENT,
            track_stroke_width: 0.0,
            track_corner_radius: self.tokens.spacing.radius_compact,
            highlight_fill: self.tokens.card_fill,
            highlight_inset: 3.0,
            segment_corner_radius: self.tokens.spacing.radius_tight,
            label_idle: self.tokens.muted_foreground.with_alpha(0.85),
            label_active: self.tokens.surface_foreground,
            label_style: self.body_style(),
        }
    }

    /// Default `Select` open-list look (#581) — see [`SelectListStyle`]'s
    /// own doc.
    pub fn select_list(&self) -> SelectListStyle {
        SelectListStyle {
            list_fill: self.tokens.surface,
            list_stroke: self.tokens.border.with_alpha(0.18),
            list_stroke_width: self.tokens.spacing.stroke_width_hairline,
            corner_radius: self.tokens.spacing.radius_compact,
            option_highlighted_fill: self.tokens.accent,
            label_idle: self.tokens.surface_foreground,
            label_selected: self.tokens.primary,
            label_style: self.body_style(),
        }
    }

    /// Default progress-bar look. Shares its track tone + fill tint with
    /// [`Self::slider`] so a panel that mixes both widgets reads as one
    /// family.
    pub fn progress_bar(&self) -> ProgressBarStyle {
        ProgressBarStyle {
            track_fill: self.tokens.surface_sunken,
            track_stroke: self.tokens.border.with_alpha(0.18),
            track_stroke_width: self.tokens.spacing.stroke_width_hairline,
            corner_radius: self.tokens.spacing.radius_tight,
            filled_fill: self.tokens.primary.with_alpha(0.88),
        }
    }

    /// Default counter-chip look: a secondary-toned pill for the icon+count
    /// body, and a darker surface-toned bubble for the hover/focus tooltip.
    pub fn counter_chip(&self) -> CounterChipStyle {
        let count_style = TextStyle {
            align: TextAlign::Start,
            color: self.tokens.secondary_foreground,
            ..self.body_style()
        };
        let tooltip_text_style = TextStyle {
            align: TextAlign::Center,
            color: self.tokens.surface_foreground,
            font_size_px: 11.0,
            line_height_px: 14.0,
            ..self.body_style()
        };
        CounterChipStyle {
            chip_fill: self.tokens.secondary,
            chip_stroke: self.tokens.border.with_alpha(0.22),
            chip_stroke_width: self.tokens.spacing.stroke_width_hairline,
            corner_radius: self.tokens.spacing.radius_relaxed,
            padding: Insets::symmetric(8.0, 4.0),
            icon_tint: self.tokens.secondary_foreground,
            count_style,
            tooltip_fill: self.tokens.surface,
            tooltip_stroke: self.tokens.border,
            tooltip_stroke_width: self.tokens.spacing.stroke_width_hairline,
            tooltip_corner_radius: self.tokens.spacing.radius_compact,
            tooltip_padding: Insets::symmetric(6.0, 3.0),
            tooltip_text_style,
            tooltip_gap: 6.0,
        }
    }

    /// Tailwind's default `md:` breakpoint (`48rem` at the 16px root shadcn
    /// pins) — the exact cutoff its `Input` recipe's `text-base md:text-sm`
    /// class pair switches on (#437). Mirrors (and, since #473, is defined
    /// in terms of) `mikui_runtime::BREAKPOINT_MD_PX` — the general
    /// `sm:`/`md:` class-prefix mechanism #473 added to `mikui-runtime`'s
    /// class-string parser, which this Input-specific constant predates.
    /// `input_for_viewport`/`input_invalid_for_viewport` stay their own
    /// targeted resolution rather than folding into `ResolvedStyle::
    /// at_viewport` — #473's own scope note leaves that reconciliation as a
    /// "design call for whoever picks this up", and `Input`'s font-size
    /// swap is a `TextStyle` concern `ResponsiveOverride`'s small
    /// hidden/flex_column field set doesn't cover anyway.
    const INPUT_MD_BREAKPOINT_PX: f32 = mikui_runtime::BREAKPOINT_MD_PX;

    /// [`InputStyle`]'s own font-size resolution (#433), distinct from the
    /// generic [`Self::body_style`]: shadcn's real `Input` recipe sets
    /// `text-base md:text-sm` — 16px/24px line-height below
    /// [`Self::INPUT_MD_BREAKPOINT_PX`], 14px/20px at/above it — not a flat
    /// body-copy size unrelated to the Input recipe. `viewport_width` is the
    /// same logical-pixel width [`WalkOptions::viewport`](crate::walker::WalkOptions::viewport)
    /// carries; pass `f32::INFINITY` to force the desktop branch regardless
    /// of width, which is what [`Self::input_text_style`] does for the ~15
    /// pre-#437 call sites that have no viewport to hand.
    fn input_text_style_for_width(&self, viewport_width: f32) -> TextStyle {
        if viewport_width < Self::INPUT_MD_BREAKPOINT_PX {
            // shadcn's `--text-base`/`--text-base--line-height`: 1rem
            // (16px) with a `calc(1.5 / 1)` unitless line-height.
            TextStyle {
                font_size_px: 16.0,
                line_height_px: 24.0,
                ..self.body_style()
            }
        } else {
            // shadcn's `--text-sm`/`--text-sm--line-height`: 0.875rem
            // (14px) with a `calc(1.25 / 0.875)` unitless line-height.
            TextStyle {
                font_size_px: TEXT_SM.font_size_px,
                line_height_px: TEXT_SM.line_height_px,
                ..self.body_style()
            }
        }
    }

    /// [`Self::input_text_style_for_width`], forced to the desktop
    /// (`md:text-sm`) branch (#433) — the resolution every pre-#437
    /// `theme.input(active)`/`theme.input_invalid(active)` call site still
    /// gets, since none of them has a real viewport width to hand. Callers
    /// that do (today: `crate::walker`'s real paint/measure/hit-test paths)
    /// use [`Self::input_for_viewport`]/[`Self::input_invalid_for_viewport`]
    /// instead.
    fn input_text_style(&self) -> TextStyle {
        self.input_text_style_for_width(f32::INFINITY)
    }

    /// Shared [`InputStyle`] resolution for [`Self::input`] and
    /// [`Self::input_for_viewport`] — identical except for which
    /// `text_style` (and thus which centering `padding`) gets baked in.
    fn input_resolve(
        &self,
        active: bool,
        text_style: TextStyle,
        blend_space: BlendSpace,
        backdrop: Color,
    ) -> InputStyle {
        // Vertical padding centers one line of `text_style` inside the
        // fixed `input_height` box (#433 review follow-up): a flat 1px
        // padding left most of a 36px-tall box above the text/caret, and
        // `text_field_editable`'s selection/caret quads are drawn at
        // exactly `text_rect.size.height`, so an uncentered inset would
        // have painted an oversized caret bar too. Same for both
        // focus states — the box never resizes when focus changes.
        let vertical_padding =
            ((self.tokens.spacing.input_height - text_style.line_height_px) / 2.0).max(0.0);
        // #532: shadcn's box model is `border: 1px` + `padding-left: 12px`
        // (`px-3`), and the border sits *outside* the padding box (CSS
        // border-box), so the real outer-edge-to-text-start distance is
        // `stroke_width_hairline + 12px`, not a flat 12px. `input_box`
        // (`components::text_field.rs`) draws that same border as an inward
        // band of `stroke_width_hairline` within `rect` (`tessellate_quad`'s
        // straight-edge lane), so skipping it here left text (and the caret/
        // selection quads, which share this `padding`) starting one border-
        // width too far left. Vertical is unaffected: the border eats
        // equally from `input_height`'s top and bottom, so centering against
        // the full box already lands text at the same vertical center as
        // centering against the border-shrunk content box.
        let horizontal_padding = 12.0 + self.tokens.spacing.stroke_width_hairline;
        let padding = Insets::symmetric(horizontal_padding, vertical_padding);
        // shadcn's `dark:bg-input/30` (#433): `color-mix(in oklab,
        // var(--input) 30%, transparent)` scales `--input`'s own alpha
        // rather than overriding it — see `ThemeTokens::input`'s doc
        // comment for the compiled-CSS evidence. That's the literal
        // *sRGB-space* alpha a browser would composite; this renderer
        // blends in linear light (ADR 0006, correct for anti-aliased
        // text), which makes the same nominal alpha read visibly
        // brighter against a dark surface (a fresh #433 review measured
        // this fill rendering as `rgb(64,64,64)` here vs. the
        // `rgb(32,32,32)` a browser would show for the same alpha).
        // `linear_alpha_for_srgb_blend` solves for the linear alpha that
        // reproduces shadcn's sRGB-composited look through this
        // renderer's own linear-light GPU blend, given the background the
        // fill actually sits on — `backdrop`, the real ambient color this
        // node paints on top of (#546 review round 3: *not* a hardcoded
        // token). Earlier rounds of this fix each hardcoded one fixed
        // guess here — `card_fill` (the pre-#546 assumption that every
        // real `TextField` is nested in a `Card`, since
        // `examples/showcase-common`'s gallery is) and then, round 2,
        // `tokens.surface` (since the actual shadcn reference this
        // renderer is matched against,
        // `examples/shadcn-parity/shadcn.html`'s `.parity-input-row`, puts
        // its `<input>` elements directly in the page body, sibling to —
        // not inside — `.parity-card`) — but both are real, valid shadcn
        // placements that legitimately render at *different* pixel values:
        // a translucent `dark:bg-input/30` fill composites with whatever
        // is actually behind it, so a bare-page `Input` (shadcn's own
        // measured `rgb(21,21,21)`-ish) and a `Card`-nested one (this
        // renderer's own `component-gallery-input.png` fixture,
        // `rgb(33,33,33)`-ish against `card_fill`) are both correct for
        // their own context, not two candidates to pick one winner from.
        // `backdrop` is `WgpuRenderCtx::current_background` for the one
        // real paint-path caller (`render_text_field`) — the same
        // ambient-backdrop cascade `render_card`/`render_view` already
        // maintain for disabled-dimming (#506) — so this always resolves
        // against whatever is really there, Card or bare page alike. The
        // context-free callers below ([`Self::input`]/
        // [`Self::input_for_viewport`], which have no render context to
        // ask) default `backdrop` to `tokens.surface`, mirroring `walk`'s
        // own root-level default (`options.root_backdrop`'s fallback).
        //
        // #546 review round 2: that correction is only *correct* for a
        // [`BlendSpace::Linear`] target (every native `WgpuApp` mode) —
        // `linear_alpha_for_srgb_blend` exists purely to counteract this
        // renderer's own linear-light GPU blend, which never happens on a
        // [`BlendSpace::SrgbDirect`] target (the common `EncodedUnorm`
        // browser-canvas case, `crates/web/src/canvas.rs`'s own
        // `color_space`/`BlendSpace` wiring). That target's
        // `fs_ui_triangles_encode_srgb` shader writes already-encoded sRGB
        // values that the GPU's fixed-function blend unit then composites
        // *directly*, with no linear decode/re-encode — exactly the naive
        // sRGB blend `idle_fill_css_alpha` already is (and, unlike the
        // `Linear` branch, independent of `backdrop`: a direct sRGB blend
        // composites correctly against *any* real backdrop at paint time
        // without needing one baked into the alpha). Correcting for a
        // linear blend that never happens there under-corrects the alpha
        // right back down near the pre-#546 `rgb(12,12,12)`-ish look —
        // `BlendSpace`'s own doc (`crate::components::button`) calls this
        // out as the general #512 lesson: match whichever space the actual
        // target blends in, never assume one uniformly.
        //
        // #540: this fill is computed once and reused for both focus
        // states — shadcn's real `Input` recipe never conditions
        // `dark:bg-input/30` on `focus-visible`, only the border/ring do
        // (`input_focus_stroke` below), so a prior `input_active_fill`
        // token that brightened this fill on focus was diverging from
        // shadcn's actually-flat look, not preserving it.
        let idle_fill_css_alpha = self.tokens.input.a * 0.30;
        let idle_fill_alpha = match blend_space {
            BlendSpace::Linear => crate::types::linear_alpha_for_srgb_blend(
                self.tokens.input,
                backdrop,
                idle_fill_css_alpha,
            ),
            BlendSpace::SrgbDirect => idle_fill_css_alpha,
        };
        // shadcn's `dark:bg-input/30` is a dark-mode-*only* variant —
        // the base recipe is `bg-transparent` (#433 review follow-up:
        // see `ThemeTokens::input_idle_fill_opacity`'s doc comment). A
        // light-palette theme sets that multiplier to `0.0`, making
        // this fully transparent rather than a lighter tint.
        let idle_fill_alpha = idle_fill_alpha * self.tokens.input_idle_fill_opacity;
        let fill = self.tokens.input.with_alpha(idle_fill_alpha);
        if active {
            InputStyle {
                fill,
                stroke: self.tokens.input_focus_stroke,
                // #503: typed text must read as distinct from placeholder
                // text (`muted_foreground`, `walker.rs`'s placeholder
                // paint) — shadcn's reference uses the near-black
                // `--foreground` for entered values, not the muted tone.
                // `surface_foreground` is this renderer's own resolution of
                // `--foreground` (`color_role_foreground`'s
                // `ColorRole::Foreground` arm in `walker.rs`).
                text_color: self.tokens.surface_foreground.with_alpha(1.0),
                text_style,
                corner_radius: self.tokens.spacing.radius_compact,
                stroke_width: self.tokens.spacing.stroke_width_hairline,
                padding,
                // #504: solid, not alpha-multiplied — shadcn's real
                // `selection:bg-primary` has no opacity suffix.
                selection_fill: self.tokens.input_selection_fill,
                selected_text_color: self.tokens.primary_foreground,
                caret_color: self.tokens.surface_foreground.with_alpha(1.0),
            }
        } else {
            InputStyle {
                fill,
                // Full-strength `--input` (#433), not `border` — shadcn's
                // real `Input` is `border-input`, a distinct (slightly
                // stronger) token from the generic `border`, at full
                // opacity rather than a further-dampened hairline.
                //
                // #1240: CSS paints this border over the input's own tinted
                // fill, so a translucent `--input` is solved against that
                // fill composited on `backdrop`, not on `backdrop` alone.
                stroke: stroke_for_blend_space(
                    self.tokens.input,
                    self.tokens
                        .input
                        .with_alpha(idle_fill_css_alpha * self.tokens.input_idle_fill_opacity),
                    backdrop,
                    blend_space,
                ),
                // #503: see the `active` branch's comment above.
                text_color: self.tokens.surface_foreground.with_alpha(1.0),
                text_style,
                corner_radius: self.tokens.spacing.radius_compact,
                stroke_width: self.tokens.spacing.stroke_width_hairline,
                // #504: solid, not alpha-multiplied — see the `active`
                // branch's own comment above.
                selection_fill: self.tokens.input_selection_fill,
                selected_text_color: self.tokens.primary_foreground,
                caret_color: self.tokens.surface_foreground.with_alpha(1.0),
                padding,
            }
        }
    }

    /// Text input chrome. `active` means focused for keyboard editing.
    /// Always resolves [`InputStyle::text_style`] to the desktop
    /// (`md:text-sm`) branch (#433) — this method has no viewport width to
    /// consult, so it can't do otherwise. The call sites across
    /// `crate::components::text_field`/`crate::pointer`
    /// that predate #437's viewport plumbing keep calling this unchanged;
    /// [`Self::input_for_viewport`] is the #437 twin for callers (today:
    /// `crate::walker`'s real paint/measure/hit-test paths) that do have one
    /// — same "new method, not a changed signature" shape as
    /// [`Self::input_invalid`] below.
    pub fn input(&self, active: bool) -> InputStyle {
        // #1240: a normal window clears to `surface` forced opaque
        // (`WgpuApp::clear_color_for_theme(false)`); the token's own alpha
        // (0.9 in dark) is not what sits under the input.
        self.input_and_blend_space(
            active,
            BlendSpace::Linear,
            self.tokens.surface.with_alpha(1.0),
        )
    }

    /// [`Self::input`], but resolving the idle fill's alpha for the actual
    /// `blend_space`/`backdrop` the target composites against (#546
    /// review round 4) instead of always assuming
    /// [`BlendSpace::Linear`]/`tokens.surface` — the same reason
    /// [`Self::input_for_viewport_and_blend_space`] exists for
    /// [`Self::input_for_viewport`], but keeping this method's own
    /// viewport-independent, always-desktop `text_style` resolution
    /// (`input_text_style()`, not `input_text_style_for_width`): a caller
    /// painting an input onto a `Card` has a real `backdrop` to hand but no
    /// *viewport* — its input box's own pixel width is not a viewport
    /// width, and resolving `text_style` against it as if it were (via
    /// [`Self::input_for_viewport_and_blend_space`]) would wrongly trip
    /// the `md:` breakpoint for a typically-narrow inspector field.
    pub fn input_and_blend_space(
        &self,
        active: bool,
        blend_space: BlendSpace,
        backdrop: Color,
    ) -> InputStyle {
        self.input_resolve(active, self.input_text_style(), blend_space, backdrop)
    }

    /// [`Self::input`], but resolving [`InputStyle::text_style`] (and the
    /// `padding` that centers it) against a real viewport width (#437)
    /// instead of always assuming the desktop (`md:text-sm`) branch — see
    /// `input_text_style_for_width`. `viewport_width` should be the
    /// same logical-pixel width the caller laid out / is painting against
    /// this frame (`WalkOptions::viewport.width` for `crate::walker`'s own
    /// callers), so the font size this resolves never disagrees with the
    /// one `WgpuLeafMeasure::measure_text_field` reserved layout space for.
    /// Always resolves the idle fill for [`BlendSpace::Linear`] against
    /// `tokens.surface` (#546) — correct for a bare-page `Input` in every
    /// native `WgpuApp` mode, which is every pre-#546 caller of this
    /// method; [`Self::input_for_viewport_and_blend_space`] is the #546
    /// twin for callers (today: `crate::walker`'s real paint path) that
    /// know the actual target's `BlendSpace` *and* the real backdrop this
    /// particular `Input` paints on top of (not necessarily the bare
    /// page — see that method's own doc).
    pub fn input_for_viewport(&self, active: bool, viewport_width: f32) -> InputStyle {
        self.input_for_viewport_and_blend_space(
            active,
            viewport_width,
            BlendSpace::Linear,
            // #1240: the opaque clear colour, as in [`Self::input`].
            self.tokens.surface.with_alpha(1.0),
        )
    }

    /// [`Self::input_for_viewport`], but resolving the idle fill's alpha
    /// for the actual `blend_space` the target composites in, and the
    /// actual `backdrop` this `Input` paints on top of (#546) — see
    /// `input_resolve`'s own doc comment for why neither can be a fixed
    /// default: a [`BlendSpace::SrgbDirect`] target (the common
    /// `EncodedUnorm` browser-canvas case) needs a different correction
    /// than [`BlendSpace::Linear`], and a `Card`-nested `Input` sits on a
    /// different, real backdrop than one directly on the bare page — both
    /// render at genuinely different, individually-correct pixel values.
    /// `crate::walker::render_text_field` is the only caller that has a
    /// real `blend_space`/backdrop to hand (`WalkOptions::blend_space`,
    /// `WgpuRenderCtx::current_background`); every other caller keeps
    /// going through [`Self::input_for_viewport`]'s `BlendSpace::Linear`/
    /// `tokens.surface` defaults.
    pub fn input_for_viewport_and_blend_space(
        &self,
        active: bool,
        viewport_width: f32,
        blend_space: BlendSpace,
        backdrop: Color,
    ) -> InputStyle {
        self.input_resolve(
            active,
            self.input_text_style_for_width(viewport_width),
            blend_space,
            backdrop,
        )
    }

    /// Invalid-state text input chrome (#312 — the shadcn `aria-invalid`
    /// convention's wgpu visual treatment): [`Self::input`]'s chrome with
    /// the stroke swapped to `destructive` so an invalid field reads as
    /// such regardless of focus, mirroring `mikui-web`'s
    /// `[aria-invalid="true"]` CSS rule and `mikui-console`'s invalid
    /// marker. A separate method rather than an `invalid: bool` parameter
    /// on [`Self::input`] so that method's existing callers keep compiling
    /// unchanged.
    pub fn input_invalid(&self, active: bool) -> InputStyle {
        let mut style = self.input(active);
        style.stroke = self.tokens.destructive;
        style.stroke_width = style
            .stroke_width
            .max(self.tokens.spacing.stroke_width_hairline * 1.5);
        style
    }

    /// [`Self::input_invalid`]'s #437 viewport-aware twin, mirroring how
    /// [`Self::input_for_viewport`] relates to [`Self::input`].
    pub fn input_invalid_for_viewport(&self, active: bool, viewport_width: f32) -> InputStyle {
        self.input_invalid_for_viewport_and_blend_space(
            active,
            viewport_width,
            BlendSpace::Linear,
            // #1240: the opaque clear colour, as in [`Self::input`].
            self.tokens.surface.with_alpha(1.0),
        )
    }

    /// [`Self::input_invalid_for_viewport`], but resolving the idle fill's
    /// alpha for the actual `blend_space`/`backdrop` the target composites
    /// against (#546), mirroring how
    /// [`Self::input_for_viewport_and_blend_space`] relates to
    /// [`Self::input_for_viewport`].
    pub fn input_invalid_for_viewport_and_blend_space(
        &self,
        active: bool,
        viewport_width: f32,
        blend_space: BlendSpace,
        backdrop: Color,
    ) -> InputStyle {
        let mut style =
            self.input_for_viewport_and_blend_space(active, viewport_width, blend_space, backdrop);
        style.stroke = self.tokens.destructive;
        style.stroke_width = style
            .stroke_width
            .max(self.tokens.spacing.stroke_width_hairline * 1.5);
        style
    }

    /// Modal dialog chrome: the full-viewport backdrop scrim plus the roomy
    /// panel preset (#188). Two stacked dialogs each call this and compose
    /// correctly without any special-casing — the second call's backdrop
    /// quad paints over the first dialog's panel (dimming it further)
    /// before the second dialog's own panel paints on top of that.
    pub fn dialog(&self) -> DialogStyle {
        DialogStyle {
            backdrop: self.tokens.backdrop,
            panel: self.panel_style(),
        }
    }

    /// Default scrollbar look. Solid thumb on a transparent channel — #426:
    /// matches mkui-web's DOM pane, which resolves the thumb from the same
    /// `border` token with no extra alpha multiplier (shadcn's
    /// `bg-border` thumb class is likewise un-faded). The unconditional
    /// `.with_alpha(0.55)` this used to apply made the WGPU thumb visibly
    /// more translucent than both references in the same theme/mode.
    pub fn scrollbar(&self) -> ScrollbarStyle {
        ScrollbarStyle {
            track_fill: self.tokens.scrollbar_track,
            thumb_fill: self.tokens.border,
            min_thumb_len: 24.0,
            focus_ring_color: self.tokens.primary_ring,
        }
    }

    /// Default swatch chrome.
    pub fn swatch(&self) -> SwatchStyle {
        SwatchStyle {
            stroke: self.tokens.swatch_stroke,
            stroke_width: self.tokens.spacing.stroke_width_hairline,
            corner_radius: self.tokens.spacing.radius_swatch,
        }
    }

    /// Resolve `(variant, size)` to a concrete [`ButtonStyle`]. The two axes
    /// are combined cva-style: the variant picks the color palette, the size
    /// picks corner radius / stroke width / label text style.
    ///
    /// All shipped sizes use the same 14px/20px label typography as
    /// desktop inputs. Each size can override those metrics.
    pub fn button_style(&self, variant: ButtonVariant, size: ButtonSize) -> ButtonStyle {
        self.button_style_for_blend_space(variant, size, BlendSpace::Linear, self.tokens.card_fill)
    }

    /// [`Self::button_style`], but resolving `ButtonVariant::Outline`'s two
    /// translucent `input`-tinted fills (idle `/30`, hover `/50`) for the
    /// actual `blend_space`/`backdrop` the target composites against,
    /// instead of always assuming [`BlendSpace::Linear`]/`tokens.card_fill`
    /// (#492 review). This is the exact #546 lesson `input_resolve`
    /// (crate-private — see [`Self::input_and_blend_space`] for its public
    /// face) already applies for `InputStyle`'s own analogous `input`-
    /// tinted fill: `linear_alpha_for_srgb_blend`'s correction only holds
    /// for a
    /// [`BlendSpace::Linear`] target (every native `WgpuApp` mode) against
    /// the real backdrop the fill actually composites over — a
    /// [`BlendSpace::SrgbDirect`] target (`crates/web/src/canvas.rs`'s
    /// browser-canvas path) blends the already-encoded sRGB value
    /// directly, with no linear decode/re-encode to counteract, so
    /// applying that correction there under-corrects the alpha — per
    /// review, a hardcoded `Linear`/`card_fill` assumption rendered the
    /// dark-theme hover tint as `rgb(26,26,26)` on an `SrgbDirect` target
    /// instead of the intended `rgb(40,40,40)`, confirmed by
    /// `button_style_outline_active_fill_rendered_pixel_matches_the_
    /// reviews_cited_value_under_srgb_direct_blend_space` below — and a
    /// hardcoded `card_fill` backdrop is simply wrong over any backdrop
    /// that isn't actually `card_fill`.
    /// #452 also calibrates Default's CSS `/90` active fill here (measured
    /// `92` versus DOM `46` over white before correction). Ghost's CSS hover
    /// fallback is resolved separately by the walker. The walker supplies
    /// the actual backdrop and blend space. Context-free callers retain
    /// [`Self::button_style`]'s Linear/card backdrop assumption.
    /// Same "new method, not a changed signature" precedent as
    /// [`Self::input`] vs. [`Self::input_and_blend_space`].
    pub fn button_style_for_blend_space(
        &self,
        variant: ButtonVariant,
        size: ButtonSize,
        blend_space: BlendSpace,
        backdrop: Color,
    ) -> ButtonStyle {
        let spacing = &self.tokens.spacing;
        let stroke_width = spacing.stroke_width_hairline;
        let (corner_radius, label) = match size {
            ButtonSize::Default => (spacing.radius_card, None),
            ButtonSize::Sm => (spacing.radius_compact, spacing.button_label_sm),
            ButtonSize::Lg => (spacing.radius_relaxed, spacing.button_label_lg),
            ButtonSize::Icon => (spacing.radius_tight, spacing.button_label_icon),
        };
        let label = label.unwrap_or(spacing.button_label);
        let padding_x = spacing.button_padding_x;
        // #434: every button label uses shadcn's medium weight.
        let label_style = TextStyle {
            font_size_px: label.font_size_px,
            line_height_px: label.line_height_px,
            align: TextAlign::Center,
            weight: FontWeight::Medium,
            ..self.body_style()
        };

        match variant {
            // #506 review round 7: shadcn's real Default button has no
            // border in any state — `.btn.parity-btn { border: none; ... }`
            // in `examples/shadcn-parity/mikui.css`, with only
            // `.btn-outline.parity-btn` adding `border: 1px solid`. This
            // variant's `idle_stroke`/`active_stroke` previously painted a
            // visible ring-colored border anyway (a pre-existing bug,
            // predating this issue — `render_button`/`button_with` draw
            // `style.*_stroke` unconditionally for every variant), so every
            // Default button showed a faint border shadcn's reference never
            // has. `Color::TRANSPARENT` mirrors `Link`'s own borderless
            // convention just below.
            ButtonVariant::Default => ButtonStyle {
                idle_fill: self.tokens.button_default_idle_fill,
                idle_stroke: Color::TRANSPARENT,
                idle_label: self.tokens.button_default_idle_label,
                active_fill: css_neutral_fill(
                    self.tokens.button_default_active_fill,
                    backdrop,
                    blend_space,
                ),
                active_stroke: Color::TRANSPARENT,
                active_label: self.tokens.button_default_active_label,
                corner_radius,
                stroke_width,
                label_style,
                padding_x,
                focus_ring_color: self.tokens.primary_ring,
                disabled_backdrop: self.tokens.card_fill,
            },
            // #529: shadcn's real Destructive button has no border in any
            // state, same as Default (#506 round 7) — `.btn.parity-btn {
            // border: none; ... }` is the base rule for every variant,
            // only `.btn-outline.parity-btn` adds one. `idle_stroke`/
            // `active_stroke` previously painted a visible destructive-
            // colored border anyway (`render_button`/`button_with` draw
            // `style.*_stroke` unconditionally). `Color::TRANSPARENT`
            // mirrors `Default`'s/`Link`'s own borderless convention.
            ButtonVariant::Destructive => ButtonStyle {
                idle_fill: self.tokens.destructive.multiply_alpha(0.6),
                idle_stroke: Color::TRANSPARENT,
                idle_label: self.tokens.destructive_foreground,
                active_fill: self.tokens.destructive,
                active_stroke: Color::TRANSPARENT,
                active_label: self.tokens.destructive_foreground,
                corner_radius,
                stroke_width,
                label_style,
                padding_x,
                focus_ring_color: self.tokens.primary_ring,
                disabled_backdrop: self.tokens.card_fill,
            },
            // #482: real shadcn's outline recipe (`examples/shadcn-parity/
            // shadcn.html`'s `data-variant="outline"` button, mirrored by
            // `examples/shadcn-parity/mikui.css`'s `.btn-outline.parity-btn`
            // rule) is `border bg-background ... text-foreground
            // dark:border-input dark:bg-input/30` — a fill matching the page
            // background (fully transparent in light mode) with a visible
            // border, not the distinct `muted` gray swatch `idle_fill`
            // resolved to pre-#482 (the same tone `Secondary`/`Ghost` use
            // for their own idle fills, which read Outline as a solid
            // filled button rather than an outlined one). The dark-mode-only
            // `dark:bg-input/30` tint (`mikui.css`'s own `.dark .btn-outline`
            // comment, #376) is the *same* light/dark split
            // `WgpuTheme::input`'s own idle fill already resolves (#433) —
            // this reuses that exact derivation (`input`'s own alpha *
            // 0.30, corrected for this renderer's linear blend via
            // `linear_alpha_for_srgb_blend`, then scaled by
            // `input_idle_fill_opacity` so a light theme's `0.0` collapses
            // it to fully transparent) rather than a flat `tokens.surface`
            // literal, which would paint as a visible mismatched swatch
            // wherever Outline sits on something other than the bare page
            // background. `card_fill` is the backdrop
            // `linear_alpha_for_srgb_blend` corrects against for the same
            // reason `WgpuTheme::input`'s own idle fill uses it
            // (`input_resolve`'s own doc comment): `examples/shadcn-parity`'s
            // fixture renders its own Outline ("Cancel") button inside a
            // Card footer, the same compositing backdrop as that module's
            // `TextField`s.
            // `idle_stroke: self.tokens.input` mirrors shadcn's own
            // `border-input` in dark mode; light mode's `--input` already
            // equals its `--border` (`examples/shadcn-parity`'s
            // `light_theme()` sets both to the same value, matching
            // `tokens.css`'s pinned `--input`/`--border` light values), so
            // this needs no light/dark branch of its own.
            ButtonVariant::Outline => {
                // #492 review: `linear_alpha_for_srgb_blend`'s correction
                // only holds for a `BlendSpace::Linear` target — an
                // `SrgbDirect` target (the browser-canvas path) already
                // blends in sRGB space with no linear decode/re-encode to
                // counteract, so applying it there under-corrects the
                // alpha (see this method's own doc comment for the
                // measured regression). Mirrors `input_resolve`'s
                // identical `match blend_space` branch for `InputStyle`'s
                // own `input`-tinted fill.
                let idle_fill_css_alpha = self.tokens.input.a * 0.30;
                let idle_fill_alpha = match blend_space {
                    BlendSpace::Linear => crate::types::linear_alpha_for_srgb_blend(
                        self.tokens.input,
                        backdrop,
                        idle_fill_css_alpha,
                    ),
                    BlendSpace::SrgbDirect => idle_fill_css_alpha,
                } * self.tokens.input_idle_fill_opacity;
                // #492: the dark-mode hover recipe (`dark:hover:bg-
                // input/50`) tints from the same `input` token as
                // `idle_fill` above, just at a higher CSS alpha (`/50`
                // vs. `/30`) — same derivation, different modifier, same
                // blend-space/backdrop-aware correction.
                let active_fill_css_alpha = self.tokens.input.a * 0.50;
                let active_fill_alpha = match blend_space {
                    BlendSpace::Linear => crate::types::linear_alpha_for_srgb_blend(
                        self.tokens.input,
                        backdrop,
                        active_fill_css_alpha,
                    ),
                    BlendSpace::SrgbDirect => active_fill_css_alpha,
                };
                let dark_hover_fill = self.tokens.input.with_alpha(active_fill_alpha);
                ButtonStyle {
                    idle_fill: self.tokens.input.with_alpha(idle_fill_alpha),
                    idle_stroke: self.tokens.input,
                    idle_label: self.tokens.surface_foreground,
                    // #509: real shadcn's own class list for this variant,
                    // verified directly against the pinned SHA's source
                    // (`shadcn-ui/ui@0e5b2e621a9ee4cf6a604bbe6c5c0d5b70561eb4`,
                    // `apps/v4/registry/new-york-v4/ui/button.tsx`), is
                    // `border bg-background shadow-xs hover:bg-accent
                    // hover:text-accent-foreground dark:border-input
                    // dark:bg-input/30 dark:hover:bg-input/50` — `primary`/
                    // `primary_foreground` here pre-#509 shared #504's root
                    // cause (this light theme's own, now-fixed silent
                    // dark-palette inheritance) *and* were architecturally
                    // the wrong token family regardless: `primary` never
                    // appears in this variant's real class list at all.
                    // `accent` matches the *light*-mode hover (`hover:bg-
                    // accent`) exactly; real shadcn's *dark*-mode hover is a
                    // different recipe entirely (`dark:hover:bg-input/50`,
                    // not `accent`). #492: branch between the two per theme
                    // via `input_idle_fill_opacity` (the same 0.0-light /
                    // 1.0-dark scalar `idle_fill` above already branches
                    // on) instead of always applying the light-only
                    // `accent` recipe regardless of theme — `lerp` from
                    // `accent` (`t = 0.0`, light) to `dark_hover_fill`
                    // (`t = 1.0`, dark) so a theme instance between the two
                    // blends rather than hard-switching. `text-accent-
                    // foreground` carries no `dark:` override in shadcn's
                    // own class list, so `active_label` needs no branch.
                    active_fill: self
                        .tokens
                        .accent
                        .lerp(dark_hover_fill, self.tokens.input_idle_fill_opacity),
                    // shadcn's hover classes (`hover:bg-accent hover:text-
                    // accent-foreground dark:hover:bg-input/50`) never
                    // touch `border`/`border-input` — the border stays
                    // exactly `idle_stroke`'s own value through the hover
                    // state. `tokens.surface` here pre-#492 was a stray
                    // literal with no shadcn class backing it at all.
                    active_stroke: self.tokens.input,
                    active_label: self.tokens.accent_foreground,
                    corner_radius: corner_radius.max(self.tokens.spacing.radius_relaxed),
                    stroke_width,
                    label_style,
                    padding_x,
                    focus_ring_color: self.tokens.primary_ring,
                    disabled_backdrop: self.tokens.card_fill,
                }
            }
            // #529: shadcn's real Secondary button has no border in any
            // state, same as Default (#506 round 7) — `.btn.parity-btn {
            // border: none; ... }` is the base rule for every variant,
            // only `.btn-outline.parity-btn` adds one. `idle_stroke`/
            // `active_stroke` previously painted a visible border-colored
            // ring anyway. `Color::TRANSPARENT` mirrors `Default`'s/
            // `Link`'s own borderless convention.
            ButtonVariant::Secondary => ButtonStyle {
                idle_fill: self.tokens.button_secondary_idle_fill,
                idle_stroke: Color::TRANSPARENT,
                idle_label: self.tokens.surface_foreground,
                // #509: real shadcn's own `Secondary` recipe, verified
                // against the pinned SHA's actual source, is `bg-secondary
                // text-secondary-foreground hover:bg-secondary/80` — the
                // hover class only dims `secondary`'s own alpha, it never
                // swaps to `accent` (unlike `Outline` just above) and never
                // changes the label color at all (`active_label` stays
                // `idle_label`'s own token). Dims `idle_fill` above
                // (`button_secondary_idle_fill`, the token `light_theme()`
                // actually overrides — see that fn's own override list),
                // not the raw `tokens.secondary` token itself: `light_theme`
                // never overrides `tokens.secondary` at all, so dimming
                // that one directly would silently repaint this hover in
                // the *dark* theme's `--secondary` gray even in light
                // theme — the same shape of bug #504 fixed for `primary`,
                // just one token family over; caught before this landed by
                // a `light_theme()`-specific regression test. Pre-#509
                // this resolved to `primary`/`primary_ring`/
                // `primary_foreground` instead — the wrong token family
                // *and*, in light theme specifically, #504's silently-
                // inherited-dark-palette value on top of that.
                active_fill: self.tokens.button_secondary_idle_fill.multiply_alpha(0.8),
                active_stroke: Color::TRANSPARENT,
                active_label: self.tokens.surface_foreground,
                corner_radius: corner_radius.max(self.tokens.spacing.radius_compact),
                stroke_width,
                label_style,
                padding_x,
                focus_ring_color: self.tokens.primary_ring,
                disabled_backdrop: self.tokens.card_fill,
            },
            // #529: shadcn's real Ghost button has no border in any state,
            // same as Default (#506 round 7) — `.btn.parity-btn { border:
            // none; ... }` is the base rule for every variant, only
            // `.btn-outline.parity-btn` adds one. `idle_stroke` previously
            // painted a visible border-colored ring, and `active_stroke`
            // painted `primary_ring` (the same wrong token family #506
            // round 7 fixed for `Default`'s own `active_stroke`) anyway.
            // `Color::TRANSPARENT` mirrors `Default`'s/`Link`'s own
            // borderless convention; `focus_ring_color` (still
            // `primary_ring`, unchanged) is the separate field that paints
            // the real focus ring, so this loses no focus-visible affordance.
            ButtonVariant::Ghost => ButtonStyle {
                idle_fill: self.tokens.button_ghost_idle_fill,
                idle_stroke: Color::TRANSPARENT,
                idle_label: self.tokens.muted_foreground.with_alpha(1.0),
                active_fill: self.tokens.button_ghost_active_fill,
                active_stroke: Color::TRANSPARENT,
                // Ghost keeps a dark active fill, so the label must stay on
                // a light token — `surface` would collapse to dark-on-dark
                // (the collapsed explorer toggle's "+" becomes unreadable).
                active_label: self.tokens.surface_foreground,
                corner_radius,
                stroke_width,
                label_style,
                padding_x,
                focus_ring_color: self.tokens.primary_ring,
                disabled_backdrop: self.tokens.card_fill,
            },
            ButtonVariant::Link => ButtonStyle {
                idle_fill: Color::TRANSPARENT,
                idle_stroke: Color::TRANSPARENT,
                idle_label: self.tokens.primary,
                active_fill: Color::TRANSPARENT,
                active_stroke: Color::TRANSPARENT,
                active_label: self.tokens.primary_ring,
                corner_radius: 0.0,
                stroke_width: 0.0,
                label_style,
                padding_x,
                focus_ring_color: self.tokens.primary_ring,
                disabled_backdrop: self.tokens.card_fill,
            },
        }
    }

    /// The `size`-only slice of [`Self::badge_style`]'s own resolution
    /// (#654 review follow-up) — corner radius, padding, and label text
    /// style all come from `size` alone there; `variant` only ever picks
    /// colors (fill/stroke/label color), never any of these three. Split
    /// out so a caller that needs a badge's real content box — `padding`
    /// plus a real-glyph-measured label width/height, same shape as
    /// [`Self::toggle`]'s own label sizing — doesn't have to resolve or
    /// thread a [`BadgeVariant`] through just to get there (`measure_custom`'s
    /// `"badge"` arm and `BadgeRenderer::render`, neither of which paints
    /// anything colour-dependent at this step).
    pub(crate) fn badge_label_metrics(&self, size: BadgeSize) -> (f32, Insets, TextStyle) {
        let spacing = &self.tokens.spacing;
        let (radius, metrics) = match size {
            BadgeSize::Default => (spacing.radius_compact, spacing.badge),
            BadgeSize::Sm => (spacing.radius_tight, spacing.badge_sm),
        };
        let label_style = TextStyle {
            font_size_px: metrics.label.font_size_px,
            line_height_px: metrics.label.line_height_px,
            align: TextAlign::Center,
            ..self.body_style()
        };
        (radius, metrics.padding, label_style)
    }

    /// Resolve `(variant, size)` to a concrete [`BadgeStyle`]. Mirrors the
    /// cva-style shape of [`Self::button_style`]: variant picks colour
    /// tokens, size picks corner radius / padding / label text style.
    pub fn badge_style(&self, variant: BadgeVariant, size: BadgeSize) -> BadgeStyle {
        let (corner_radius, padding, label_text) = self.badge_label_metrics(size);

        match variant {
            BadgeVariant::Default => BadgeStyle {
                fill: self.tokens.primary,
                stroke: Color::TRANSPARENT,
                stroke_width: 0.0,
                label_color: self.tokens.primary_foreground,
                corner_radius,
                padding,
                label_style: label_text,
            },
            BadgeVariant::Destructive => BadgeStyle {
                fill: self.tokens.destructive,
                stroke: Color::TRANSPARENT,
                stroke_width: 0.0,
                label_color: self.tokens.destructive_foreground,
                corner_radius,
                padding,
                label_style: label_text,
            },
            BadgeVariant::Outline => BadgeStyle {
                fill: Color::TRANSPARENT,
                stroke: self.tokens.border,
                stroke_width: self.tokens.spacing.stroke_width_hairline,
                label_color: self.tokens.muted_foreground,
                corner_radius,
                padding,
                label_style: label_text,
            },
            BadgeVariant::Secondary => BadgeStyle {
                fill: self.tokens.secondary,
                stroke: Color::TRANSPARENT,
                stroke_width: 0.0,
                label_color: self.tokens.secondary_foreground,
                corner_radius,
                padding,
                label_style: label_text,
            },
            BadgeVariant::Ghost => BadgeStyle {
                fill: Color::TRANSPARENT,
                stroke: Color::TRANSPARENT,
                stroke_width: 0.0,
                label_color: self.tokens.muted_foreground,
                corner_radius,
                padding,
                label_style: label_text,
            },
            // TODO: emit a hover-underline once the SDF text path lands (the
            // current bitmap fallback in `tessellation.rs` has no underline
            // primitive). Colours + structure match shadcn's Button Link.
            BadgeVariant::Link => BadgeStyle {
                fill: Color::TRANSPARENT,
                stroke: Color::TRANSPARENT,
                stroke_width: 0.0,
                label_color: self.tokens.primary,
                corner_radius: 0.0,
                padding,
                label_style: label_text,
            },
        }
    }

    /// Resolve the tooltip bubble's look-and-feel (#192). Unlike `badge`
    /// and `dot`, a tooltip has no variant/size axis — one look for every
    /// anchor, matching shadcn's single-variant `Tooltip`.
    pub fn tooltip_style(&self) -> TooltipStyle {
        TooltipStyle {
            fill: self.tokens.card_fill,
            stroke: self.tokens.card_border,
            stroke_width: self.tokens.spacing.stroke_width_hairline,
            label_color: self.tokens.surface_foreground,
            corner_radius: self.tokens.spacing.radius_compact,
            padding: Insets::symmetric(8.0, 6.0),
            label_style: TextStyle {
                font_size_px: 12.0,
                line_height_px: 16.0,
                align: TextAlign::Center,
                ..self.body_style()
            },
        }
    }

    /// Resolve `variant` to a concrete [`ToastStyle`]. No `size` axis — see
    /// [`ToastVariant`]'s doc comment. Every color comes from an existing
    /// semantic token (`surface`/`success`/`warning`/`destructive`); #193
    /// adds no new [`ThemeTokens`] field.
    pub fn toast_style(&self, variant: ToastVariant) -> ToastStyle {
        let (fill, label_color) = match variant {
            ToastVariant::Success => (self.tokens.success, self.tokens.success_foreground),
            ToastVariant::Warning => (self.tokens.warning, self.tokens.warning_foreground),
            ToastVariant::Destructive => {
                (self.tokens.destructive, self.tokens.destructive_foreground)
            }
            // Future shared severities retain a readable neutral fallback.
            _ => (self.tokens.surface, self.tokens.surface_foreground),
        };
        ToastStyle {
            fill,
            stroke: self.tokens.border.with_alpha(0.18),
            stroke_width: self.tokens.spacing.stroke_width_hairline,
            label_color,
            corner_radius: self.tokens.spacing.radius_card,
            padding: Insets::symmetric(12.0, 8.0),
            shadow: self.tokens.shadow,
            label_style: TextStyle {
                color: label_color,
                ..self.body_style()
            },
        }
    }

    /// Resolve a semantic [`TextVariant`] to a concrete [`TextStyle`].
    pub fn text_style(&self, variant: TextVariant) -> TextStyle {
        match variant {
            TextVariant::Heading => self.title_style(),
            TextVariant::Subheading => TextStyle {
                color: self.tokens.primary_ring,
                ..self.title_style()
            },
            TextVariant::Body => self.body_style(),
            TextVariant::Muted => TextStyle {
                color: self.tokens.muted_foreground,
                ..self.body_style()
            },
            TextVariant::Caption => TextStyle {
                color: self.tokens.muted_foreground,
                font_size_px: 10.0,
                line_height_px: 12.0,
                align: TextAlign::End,
                ..self.body_style()
            },
        }
    }

    /// Resolve a semantic `TextVariant` for the `Active` state — used when
    /// the caller flips text color with the widget's active state (e.g. the
    /// toolbar shortcut digit darkens against the active fill).
    pub fn text_style_active(&self, variant: TextVariant) -> TextStyle {
        let base = self.text_style(variant);
        match variant {
            TextVariant::Caption => TextStyle {
                color: self.tokens.caption_on_primary.with_alpha(0.85),
                ..base
            },
            _ => TextStyle {
                color: self.tokens.primary_foreground,
                ..base
            },
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    /// #1240: the resolved text and border colours of both presets are the
    /// `mikui-style` tokens converted with `oklch_to_color`, not hand
    /// literals and not the token at an extra alpha.
    #[test]
    fn text_and_border_colours_come_from_the_mikui_style_tokens() {
        for (name, theme, colors) in [
            ("light", WgpuTheme::light(), ColorTokens::light()),
            ("dark", WgpuTheme::dark(), ColorTokens::dark()),
        ] {
            let t = theme.tokens;
            let token = |o: Oklch| oklch_to_color(o);
            assert_eq!(
                theme.body_style().color,
                token(colors.foreground),
                "{name} body"
            );
            assert_eq!(
                theme.title_style().color,
                token(colors.foreground),
                "{name} title"
            );
            assert_eq!(
                theme.text_style(TextVariant::Muted).color,
                token(colors.muted_foreground),
                "{name} muted"
            );
            assert_eq!(t.muted_foreground, token(colors.muted_foreground), "{name}");
            assert_eq!(t.border, token(colors.border), "{name} border");
            assert_eq!(t.card_border, token(colors.border), "{name} card_border");
            assert_eq!(t.input, token(colors.input), "{name} input");
            assert_eq!(theme.card().stroke, token(colors.border), "{name} card()");
            assert_eq!(
                theme.panel_style().stroke.color,
                token(colors.border),
                "{name} panel"
            );
        }
        // The catalog's alphas, not the old 0.16 / 0.08 / 0.12 literals.
        assert_eq!(WgpuTheme::light().tokens.card_border.a, 1.0);
        assert_eq!(WgpuTheme::dark().tokens.border.a, 0.10);
        assert_eq!(WgpuTheme::dark().tokens.card_border.a, 0.10);
        assert_eq!(WgpuTheme::dark().tokens.input.a, 0.15);
    }

    /// #1240: solid (`Default`) button colours are exactly what main
    /// resolved before this change: bytes measured from main's themes
    /// (light `#171717` on `#fafafa`, dark `#e5e5e5` on `#171717`).
    #[test]
    fn solid_button_colours_are_unchanged() {
        let bytes = |c: Color| [to_byte(c.r), to_byte(c.g), to_byte(c.b), to_byte(c.a)];
        fn to_byte(v: f32) -> u8 {
            (v * 255.0).round() as u8
        }
        for (name, theme, fill, label) in [
            (
                "light",
                WgpuTheme::light(),
                [23, 23, 23, 255],
                [250, 250, 250, 255],
            ),
            (
                "dark",
                WgpuTheme::dark(),
                [229, 229, 229, 255],
                [23, 23, 23, 255],
            ),
        ] {
            let t = theme.tokens;
            assert_eq!(bytes(t.button_default_idle_fill), fill, "{name} idle fill");
            assert_eq!(
                bytes(t.button_default_idle_label),
                label,
                "{name} idle label"
            );
            assert_eq!(
                bytes(t.button_default_active_label),
                label,
                "{name} active label"
            );
            assert_eq!(
                t.button_default_active_fill,
                t.button_default_idle_fill.multiply_alpha(0.9),
                "{name} active fill"
            );
        }
    }

    /// #1240: a translucent border resolves, on a linear-light target, to the
    /// pixel a browser composites in sRGB; on `SrgbDirect` and for an opaque
    /// token it is left exactly as the token.
    #[test]
    fn translucent_stroke_resolves_per_blend_space() {
        let dark = WgpuTheme::dark();
        let card = oklch_to_color(ColorTokens::dark().card);
        let border = dark.tokens.card_border;
        let page = oklch_to_color(ColorTokens::dark().background);

        assert_eq!(
            stroke_for_blend_space(border, Color::TRANSPARENT, card, BlendSpace::SrgbDirect),
            border
        );
        let linear = stroke_for_blend_space(border, Color::TRANSPARENT, card, BlendSpace::Linear);
        let css = card.r + (1.0 - card.r) * border.a;
        let rendered = crate::types::linear_to_srgb(
            crate::types::srgb_to_linear(card.r)
                + (1.0 - crate::types::srgb_to_linear(card.r)) * linear.a,
        );
        assert!((rendered - css).abs() < 1.0 / 255.0, "{rendered} vs {css}");
        assert!(linear.a < border.a);

        let light = WgpuTheme::light().tokens.card_border;
        let white = Color::rgba(1.0, 1.0, 1.0, 1.0);
        assert_eq!(
            stroke_for_blend_space(light, Color::TRANSPARENT, white, BlendSpace::Linear),
            light
        );
        // The border sits over the element's own tinted fill (CSS
        // `background-clip: border-box`), not the bare page.
        let tint = Color::rgba(1.0, 1.0, 1.0, 0.045);
        assert_ne!(
            stroke_for_blend_space(border, tint, page, BlendSpace::Linear),
            stroke_for_blend_space(border, Color::TRANSPARENT, page, BlendSpace::Linear)
        );
    }

    /// #1240: over a transparent window (clear alpha 0, or any fill and
    /// backdrop whose composite is not opaque) the pixel under the border is
    /// not known, so the stroke keeps its token alpha instead of being thinned
    /// to about 1%. The normal window's opaque clear colour is still solved,
    /// and the dark `surface` token's own 0.9 alpha does not switch that off.
    #[test]
    fn a_transparent_backdrop_keeps_the_token_alpha() {
        let dark = WgpuTheme::dark();
        let border = dark.tokens.border;
        let surface = dark.tokens.surface;
        assert!(surface.a < 1.0, "dark `surface` is translucent");
        let clear = surface.with_alpha(0.0);
        let opaque = crate::walker::seed_ambient_background(&dark, None);

        for space in [BlendSpace::Linear, BlendSpace::SrgbDirect] {
            assert_eq!(
                stroke_for_blend_space(border, Color::TRANSPARENT, clear, space),
                border,
                "a bare transparent window, {space:?}"
            );
            assert_eq!(
                stroke_for_blend_space(border, dark.tokens.card_fill, clear, space),
                border,
                "a translucent card on a transparent window, {space:?}"
            );
        }

        let solved = stroke_for_blend_space(border, Color::TRANSPARENT, opaque, BlendSpace::Linear);
        assert!(solved.a < border.a, "the opaque window is still solved");
        assert_eq!(
            stroke_for_blend_space(border, dark.tokens.card_fill, opaque, BlendSpace::Linear),
            stroke_for_blend_space(
                border,
                Color::TRANSPARENT,
                srgb_over(dark.tokens.card_fill, opaque),
                BlendSpace::Linear
            ),
            "a translucent fill over an opaque window composites opaque"
        );
        // The context-free input default sits on the opaque clear colour.
        assert_eq!(
            dark.input(false).stroke,
            dark.input_and_blend_space(false, BlendSpace::Linear, opaque)
                .stroke
        );
        assert!(dark.input(false).stroke.a < dark.tokens.input.a);
    }

    /// #1240: `resolve_border_tokens` rewrites only what a theme-only painter
    /// pushed after `from`, only for the translucent border tokens, and only
    /// on `Linear`.
    #[test]
    fn resolve_border_tokens_corrects_a_painters_own_primitives() {
        use crate::types::{Primitive, Scene};
        let dark = WgpuTheme::dark();
        let rect = crate::types::Rect::new(
            crate::types::Point::new(0.0, 0.0),
            crate::types::Size::new(80.0, 24.0),
        );
        let mut scene = Scene::new(crate::types::Size::new(200.0, 100.0));
        scene.quad(crate::types::Quad {
            rect,
            fill: Color::TRANSPARENT,
            corner_radii: crate::types::CornerRadii::all(0.0),
            stroke: Some(Stroke {
                color: dark.tokens.border,
                width: 1.0,
            }),
        });
        let from = scene.primitives.len();
        crate::components::tooltip(&mut scene, rect, "tip", &dark);
        let strokes = |scene: &Scene| -> Vec<Color> {
            scene
                .primitives
                .iter()
                .filter_map(|p| match p {
                    Primitive::Quad(q) => q.stroke.map(|s| s.color),
                    #[cfg(feature = "slug")]
                    Primitive::VectorPath(path) => {
                        path.stroke.is_some().then_some(path.stroke_color)
                    }
                    #[cfg(feature = "slug")]
                    Primitive::VectorPathWithBorder { border_color, .. } => Some(*border_color),
                    _ => None,
                })
                .collect()
        };
        let mut srgb = scene.clone();
        resolve_border_tokens(
            &mut srgb,
            from,
            &dark,
            dark.tokens.surface,
            BlendSpace::SrgbDirect,
        );
        assert_eq!(
            strokes(&srgb),
            strokes(&scene),
            "SrgbDirect keeps the CSS alpha"
        );
        let opaque = crate::walker::seed_ambient_background(&dark, None);
        resolve_border_tokens_native(&mut scene, from, &dark, opaque);
        let after = strokes(&scene);
        assert_eq!(
            after[0], dark.tokens.border,
            "primitives before `from` are untouched"
        );
        assert!(
            after[1].a < dark.tokens.card_border.a,
            "the tooltip border was solved"
        );
        assert!((after[1].r - 1.0).abs() < 1e-5 && (after[1].g - 1.0).abs() < 1e-5);

        let light = WgpuTheme::light();
        let mut scene = Scene::new(crate::types::Size::new(200.0, 100.0));
        crate::components::tooltip(&mut scene, rect, "tip", &light);
        let before = strokes(&scene);
        let opaque = crate::walker::seed_ambient_background(&light, None);
        resolve_border_tokens_native(&mut scene, 0, &light, opaque);
        assert_eq!(strokes(&scene), before, "an opaque token is unchanged");
    }

    /// #366: regression guard against the "warm gold HUD" bug — every
    /// shadcn-sourced neutral token (`primary`, `muted`, `secondary`,
    /// `surface`, `surface_foreground`, `border`) must be a true gray
    /// (R == G == B), since shadcn's real neutral-theme CSS variables are
    /// all `oklch(L 0 0)` — zero chroma. A warm/saturated default (the
    /// pre-#366 `primary: Color::rgba(0.94, 0.79, 0.48, 0.92)` gold) would
    /// fail every assertion here.
    #[test]
    fn default_theme_neutral_tokens_are_true_gray() {
        let tokens = WgpuTheme::default().tokens;
        for (name, c) in [
            ("primary", tokens.primary),
            ("primary_foreground", tokens.primary_foreground),
            ("primary_ring", tokens.primary_ring),
            ("button_default_idle_fill", tokens.button_default_idle_fill),
            (
                "button_default_idle_label",
                tokens.button_default_idle_label,
            ),
            (
                "button_default_active_fill",
                tokens.button_default_active_fill,
            ),
            (
                "button_default_active_label",
                tokens.button_default_active_label,
            ),
            ("input_focus_stroke", tokens.input_focus_stroke),
            ("input_selection_fill", tokens.input_selection_fill),
            ("muted", tokens.muted),
            ("muted_foreground", tokens.muted_foreground),
            ("secondary", tokens.secondary),
            ("secondary_foreground", tokens.secondary_foreground),
            ("surface", tokens.surface),
            ("surface_foreground", tokens.surface_foreground),
            ("card_fill", tokens.card_fill),
            ("body_foreground", tokens.body_foreground),
        ] {
            assert!(
                (c.r - c.g).abs() < 1e-4 && (c.g - c.b).abs() < 1e-4,
                "{name} must be a true gray (R=G=B) to match shadcn's zero-chroma \
                 neutral tokens, got rgb({}, {}, {})",
                c.r,
                c.g,
                c.b
            );
        }
    }

    /// #522: `ButtonVariant::Default`'s idle fill/label must equal
    /// `primary`/`primary_foreground` (shadcn's real `bg-primary`/
    /// `text-primary-foreground` recipe), and the hover/active pair must
    /// derive from the idle fill at `hover:bg-primary/90`'s 90%-alpha
    /// rather than being a second, independent color.
    #[test]
    fn default_theme_button_default_idle_matches_primary_and_hover_derives_from_it() {
        let tokens = WgpuTheme::default().tokens;
        assert_eq!(
            tokens.button_default_idle_fill, tokens.primary,
            "button_default_idle_fill must equal primary (shadcn's bg-primary)"
        );
        assert_eq!(
            tokens.button_default_idle_label, tokens.primary_foreground,
            "button_default_idle_label must equal primary_foreground \
             (shadcn's text-primary-foreground)"
        );
        assert_eq!(
            tokens.button_default_active_fill,
            tokens.button_default_idle_fill.multiply_alpha(0.9),
            "button_default_active_fill must be idle_fill at 90% alpha, \
             matching shadcn's hover:bg-primary/90"
        );
        assert_eq!(
            tokens.button_default_active_label, tokens.button_default_idle_label,
            "hover must not recolor the label, only fade the fill"
        );
    }

    /// #366: `primary` must read as shadcn's real dark-mode `--primary`
    /// (`oklch(0.922 0 0)`, a near-white light gray) rather than the
    /// pre-#366 warm gold (`rgba(0.94, 0.79, 0.48, 0.92)`) — bright enough
    /// that `primary_foreground` (near-black) reads clearly on top of it.
    #[test]
    fn dark_theme_primary_matches_shadcn_near_white() {
        let tokens = WgpuTheme::dark().tokens;
        assert!(
            tokens.primary.r > 0.85,
            "primary must be near-white like shadcn's oklch(0.922 0 0), got {}",
            tokens.primary.r
        );
        assert!(
            tokens.primary_foreground.r < 0.15,
            "primary_foreground must be near-black like shadcn's oklch(0.205 0 0), got {}",
            tokens.primary_foreground.r
        );
    }

    /// #426: the scrollbar track must be fully transparent (shadcn's track
    /// wrapper carries no background class at all) and the thumb must
    /// resolve straight from the `border` token, with no alpha override —
    /// matching mkui-web's DOM pane (`var(--border)`, no extra multiplier)
    /// in the same theme/mode instead of painting a flatter, always-visible
    /// track and an always-more-translucent thumb independently of it.
    #[test]
    fn scrollbar_track_is_transparent_and_thumb_matches_border_token() {
        let theme = WgpuTheme::default();
        let style = theme.scrollbar();
        assert_eq!(
            style.track_fill.a, 0.0,
            "scrollbar track must be transparent, got alpha {}",
            style.track_fill.a
        );
        assert_eq!(
            style.thumb_fill, theme.tokens.border,
            "scrollbar thumb must resolve to the unmodified border token"
        );
    }

    /// #366: `destructive` must read as shadcn's real dark-mode
    /// `--destructive` (`oklch(0.704 0.191 22.216)`, a muted red) — red
    /// dominant over green/blue, not the pre-#366 brownish
    /// `rgba(0.72, 0.28, 0.22, 0.92)`.
    #[test]
    fn default_theme_destructive_is_shadcn_red_not_brown() {
        let tokens = WgpuTheme::default().tokens;
        assert!(
            tokens.destructive.r > tokens.destructive.g + 0.3,
            "destructive must be clearly red-dominant, got rgb({}, {}, {})",
            tokens.destructive.r,
            tokens.destructive.g,
            tokens.destructive.b
        );
        assert!(
            tokens.destructive.r > 0.9,
            "destructive's red channel must be near-saturated like shadcn's, got {}",
            tokens.destructive.r
        );
    }

    /// #482: Outline's idle fill must stay a faint, near-transparent tint
    /// derived from `input` (mirroring shadcn's `dark:bg-input/30`), not a
    /// distinct gray swatch — pre-#482 this resolved to `tokens.muted`, the
    /// same tone `Secondary`/`Ghost` use for their own idle fills, which
    /// painted Outline as a solid filled button rather than a
    /// transparent/white one with a visible border.
    #[test]
    fn button_style_outline_idle_fill_is_a_faint_input_tint_not_muted() {
        let theme = WgpuTheme::default();
        let outline = theme.button_style(ButtonVariant::Outline, ButtonSize::Default);
        assert_ne!(
            outline.idle_fill, theme.tokens.muted,
            "Outline's idle fill must not reuse the distinct `muted` gray swatch"
        );
        assert_eq!(
            (
                outline.idle_fill.r,
                outline.idle_fill.g,
                outline.idle_fill.b
            ),
            (
                theme.tokens.input.r,
                theme.tokens.input.g,
                theme.tokens.input.b
            ),
            "Outline's idle fill must tint from `input`'s own hue, matching \
             shadcn's `dark:bg-input/30` recipe"
        );
        assert!(
            outline.idle_fill.a < 0.1,
            "Outline's idle fill must stay a faint tint (shadcn's `/30` \
             modifier is low-alpha, not a solid swatch), got alpha {}",
            outline.idle_fill.a
        );
        assert_eq!(
            outline.idle_stroke, theme.tokens.input,
            "Outline's idle border must be the unmodified `input` token, matching \
             shadcn's `dark:border-input` recipe"
        );
        assert_eq!(
            outline.idle_label, theme.tokens.surface_foreground,
            "Outline's idle label must match shadcn's `text-foreground` recipe"
        );
    }

    /// #482 follow-up: a light theme's `input_idle_fill_opacity = 0.0`
    /// (`examples/shadcn-parity`'s own `light_theme()`, mirroring
    /// `WgpuTheme::input`'s own idle-fill seam, #433) must collapse
    /// Outline's idle fill to fully transparent — shadcn's light-mode
    /// recipe is `bg-background` with no tint at all, unlike dark mode's
    /// `dark:bg-input/30`.
    #[test]
    fn button_style_outline_idle_fill_is_transparent_when_input_tint_is_disabled() {
        let mut theme = WgpuTheme::default();
        theme.tokens.input_idle_fill_opacity = 0.0;
        let outline = theme.button_style(ButtonVariant::Outline, ButtonSize::Default);
        assert_eq!(
            outline.idle_fill.a, 0.0,
            "a light theme's disabled input tint must make Outline's idle fill \
             fully transparent, got alpha {}",
            outline.idle_fill.a
        );
    }

    #[test]
    fn button_style_flips_fill_on_variant() {
        let theme = WgpuTheme::default();
        let default = theme.button_style(ButtonVariant::Default, ButtonSize::Default);
        let outline = theme.button_style(ButtonVariant::Outline, ButtonSize::Default);
        assert_ne!(
            default.idle_fill, outline.idle_fill,
            "Default and Outline should resolve to different idle fills"
        );
    }

    /// #529: real shadcn's `.btn.parity-btn { border: none; ... }` is the
    /// base rule for every variant — only `.btn-outline.parity-btn` adds
    /// `border: 1px solid var(--border)`. `Default` and `Link` already got
    /// this right (`Color::TRANSPARENT`, #506 round 7); `Destructive`/
    /// `Secondary`/`Ghost` each painted a visible, non-transparent
    /// `idle_stroke`/`active_stroke` anyway — `render_button`/`button_with`
    /// draw `style.*_stroke` unconditionally for every variant, so there was
    /// no sentinel making the stroke invisible, only an actual border.
    #[test]
    fn button_style_borderless_variants_have_transparent_strokes() {
        let theme = WgpuTheme::default();
        for variant in [
            ButtonVariant::Default,
            ButtonVariant::Destructive,
            ButtonVariant::Secondary,
            ButtonVariant::Ghost,
            ButtonVariant::Link,
        ] {
            let style = theme.button_style(variant, ButtonSize::Default);
            assert_eq!(
                style.idle_stroke,
                Color::TRANSPARENT,
                "button_style({variant:?})'s idle_stroke must be transparent — \
                 real shadcn paints no border on this variant"
            );
            assert_eq!(
                style.active_stroke,
                Color::TRANSPARENT,
                "button_style({variant:?})'s active_stroke must be transparent — \
                 real shadcn paints no border on this variant"
            );
        }
    }

    /// #529: `Outline` is the one variant real shadcn *does* give a
    /// border (`.btn-outline.parity-btn { border: 1px solid var(--border);
    /// }`) — the borderless-variant sweep just above must not have swept
    /// this one up too.
    #[test]
    fn button_style_outline_still_has_a_visible_stroke() {
        let theme = WgpuTheme::default();
        let outline = theme.button_style(ButtonVariant::Outline, ButtonSize::Default);
        assert_ne!(
            outline.idle_stroke,
            Color::TRANSPARENT,
            "Outline's idle_stroke must stay visible, unlike the borderless variants"
        );
    }

    /// #509: `Outline`'s hover fill/label must resolve to `accent`/
    /// `accent_foreground`, matching real shadcn's own pinned class list
    /// (`examples/shadcn-parity/shadcn.html`'s `data-variant="outline"`
    /// button: `hover:bg-accent hover:text-accent-foreground`) — not
    /// `primary`/`primary_foreground`, which never appears in that class
    /// list at all. `alt_theme`-style distinctness (`accent != primary`
    /// in `WgpuTheme::default()`'s own dark palette) is what makes this
    /// test able to fail pre-#509 in the first place.
    #[test]
    fn button_style_outline_active_fill_resolves_to_accent_not_primary() {
        let theme = WgpuTheme::default();
        assert_ne!(
            theme.tokens.accent, theme.tokens.primary,
            "fixture must actually distinguish the two tokens for this \
             test to mean anything"
        );
        let outline = theme.button_style(ButtonVariant::Outline, ButtonSize::Default);
        assert_eq!(outline.active_fill, theme.tokens.accent);
        assert_eq!(outline.active_label, theme.tokens.accent_foreground);
    }

    /// #492: `Outline`'s hover fill must branch per theme like `idle_fill`
    /// already does — real shadcn's dark-mode hover recipe is
    /// `dark:hover:bg-input/50`, not the light-mode `hover:bg-accent` the
    /// pre-#492 code always applied regardless of theme instance. A dark
    /// theme (`input_idle_fill_opacity == 1.0`) must resolve to an
    /// `input`-hued tint, distinct from `accent`, mirroring
    /// `button_style_outline_idle_fill_is_a_faint_input_tint_not_muted`'s
    /// own idle-state coverage for the active state.
    #[test]
    fn button_style_outline_active_fill_resolves_to_input_tint_in_dark_theme() {
        let theme = WgpuTheme::dark();
        assert_eq!(
            theme.tokens.input_idle_fill_opacity, 1.0,
            "fixture must actually be in the dark-recipe regime for this \
             test to mean anything"
        );
        let outline = theme.button_style(ButtonVariant::Outline, ButtonSize::Default);
        assert_ne!(
            outline.active_fill, theme.tokens.accent,
            "a dark theme's Outline hover fill must not reuse the light-only \
             `accent` recipe — real shadcn's dark-mode hover is \
             `dark:hover:bg-input/50`, a different token family"
        );
        for (channel, got, want) in [
            ("r", outline.active_fill.r, theme.tokens.input.r),
            ("g", outline.active_fill.g, theme.tokens.input.g),
            ("b", outline.active_fill.b, theme.tokens.input.b),
        ] {
            assert!(
                (got - want).abs() < 1e-5,
                "a dark theme's Outline hover fill must tint from `input`'s \
                 own hue, matching shadcn's `dark:hover:bg-input/50` recipe \
                 — channel {channel} got {got}, want {want}"
            );
        }
        assert!(
            outline.active_fill.a > outline.idle_fill.a,
            "the hover tint's `/50` modifier must read as more opaque than \
             the idle fill's own `/30`, got hover alpha {} vs. idle alpha {}",
            outline.active_fill.a,
            outline.idle_fill.a
        );
    }

    /// #492: `input_idle_fill_opacity` must be the actual switch deciding
    /// `active_fill`'s recipe, not an incidental side effect of
    /// `WgpuTheme::light()`'s other token choices — starting from
    /// `WgpuTheme::dark()` (which would otherwise resolve the `input`-tint
    /// branch per
    /// `button_style_outline_active_fill_resolves_to_input_tint_in_dark_theme`
    /// just above) and zeroing only this one scalar must still collapse
    /// `active_fill` back to plain `accent`, proving the scalar — not the
    /// theme instance's other tokens — is what the resolver actually reads.
    #[test]
    fn button_style_outline_active_fill_stays_accent_when_input_tint_is_disabled() {
        let mut theme = WgpuTheme::dark();
        theme.tokens.input_idle_fill_opacity = 0.0;
        let outline = theme.button_style(ButtonVariant::Outline, ButtonSize::Default);
        assert_eq!(
            outline.active_fill, theme.tokens.accent,
            "zeroing input_idle_fill_opacity on a dark theme must still leave Outline's hover \
             fill at the plain `accent` recipe, got {:?}",
            outline.active_fill
        );
    }

    /// #492: shadcn's hover classes (`hover:bg-accent hover:text-accent-
    /// foreground dark:hover:bg-input/50`) never touch the border — it
    /// must stay exactly `idle_stroke`'s own value through the hover
    /// state, in both themes. Pre-#492 this was a stray `tokens.surface`
    /// literal with no shadcn class backing it at all.
    #[test]
    fn button_style_outline_active_stroke_matches_idle_stroke() {
        for theme in [WgpuTheme::light(), WgpuTheme::dark()] {
            let outline = theme.button_style(ButtonVariant::Outline, ButtonSize::Default);
            assert_eq!(
                outline.active_stroke, outline.idle_stroke,
                "Outline's hover border must stay unchanged from its idle \
                 border — shadcn's hover classes never touch border color"
            );
        }
    }

    /// #492 review: `button_style_for_blend_space`'s `linear_alpha_for_
    /// srgb_blend` correction on `active_fill` only reproduces shadcn's
    /// look on a [`BlendSpace::Linear`] target — a [`BlendSpace::
    /// SrgbDirect`] target (the browser-canvas path) never linearizes, so
    /// it must get the *uncorrected* naive `color-mix` alpha instead,
    /// mirroring `input_idle_fill_alpha_skips_the_linear_correction_
    /// under_srgb_direct_blend_space`'s own coverage for `InputStyle`'s
    /// analogous fill. Pins the alpha itself, not just a rendered pixel,
    /// so a future change that re-applies the linear correction
    /// unconditionally fails here even if a rendered-pixel tolerance
    /// papers over the (smaller, but still wrong) drift.
    #[test]
    fn button_style_outline_active_fill_alpha_skips_the_linear_correction_under_srgb_direct_blend_space(
    ) {
        let theme = WgpuTheme::dark();
        let backdrop = theme.tokens.card_fill;
        let linear = theme.button_style_for_blend_space(
            ButtonVariant::Outline,
            ButtonSize::Default,
            BlendSpace::Linear,
            backdrop,
        );
        let srgb_direct = theme.button_style_for_blend_space(
            ButtonVariant::Outline,
            ButtonSize::Default,
            BlendSpace::SrgbDirect,
            backdrop,
        );

        let naive_css_alpha = theme.tokens.input.a * 0.50;
        assert!(
            (srgb_direct.active_fill.a - naive_css_alpha).abs() < 1e-5,
            "SrgbDirect's hover fill alpha should be the uncorrected naive \
             css alpha {naive_css_alpha}, got {}",
            srgb_direct.active_fill.a
        );
        assert!(
            srgb_direct.active_fill.a > linear.active_fill.a,
            "SrgbDirect's hover alpha ({}) must be the larger, uncorrected \
             value — Linear's own correction shrinks the alpha to \
             counteract a linear-light blend that never happens under \
             SrgbDirect ({})",
            srgb_direct.active_fill.a,
            linear.active_fill.a
        );
    }

    /// #492 review: `idle_fill`'s own `linear_alpha_for_srgb_blend`
    /// correction has the exact same `BlendSpace`-conditional need as
    /// `active_fill`'s (just above) — it was already hardcoding
    /// `BlendSpace::Linear` pre-#492-review too, the same bug shape, one
    /// field over.
    #[test]
    fn button_style_outline_idle_fill_alpha_skips_the_linear_correction_under_srgb_direct_blend_space(
    ) {
        let theme = WgpuTheme::dark();
        let backdrop = theme.tokens.card_fill;
        let linear = theme.button_style_for_blend_space(
            ButtonVariant::Outline,
            ButtonSize::Default,
            BlendSpace::Linear,
            backdrop,
        );
        let srgb_direct = theme.button_style_for_blend_space(
            ButtonVariant::Outline,
            ButtonSize::Default,
            BlendSpace::SrgbDirect,
            backdrop,
        );

        let naive_css_alpha = theme.tokens.input.a * 0.30 * theme.tokens.input_idle_fill_opacity;
        assert!(
            (srgb_direct.idle_fill.a - naive_css_alpha).abs() < 1e-5,
            "SrgbDirect's idle fill alpha should be the uncorrected naive \
             css alpha {naive_css_alpha}, got {}",
            srgb_direct.idle_fill.a
        );
        assert!(
            srgb_direct.idle_fill.a > linear.idle_fill.a,
            "SrgbDirect's idle alpha ({}) must be the larger, uncorrected \
             value, same as active_fill's own check above ({})",
            srgb_direct.idle_fill.a,
            linear.idle_fill.a
        );
    }

    /// #492 review: `idle_fill`/`active_fill` must resolve against the
    /// *real* backdrop a caller passes, not a hardcoded `tokens.card_fill`
    /// guess — mirroring `input_idle_fill_resolves_against_the_real_
    /// backdrop_not_a_hardcoded_card_fill`-style coverage (see
    /// `input_resolve`'s own doc comment) for `ButtonStyle`. `tokens.
    /// surface` (the bare-page backdrop, not a `Card`) is used here as
    /// the non-`card_fill` comparison point; `button_style`'s own
    /// context-free default must still match the explicit `card_fill`
    /// call exactly, so none of this module's many other `button_style`
    /// call sites silently change behavior.
    /// #492 review (rendered-pixel check, mirroring `input_idle_fill_
    /// rendered_pixel_matches_shadcns_measured_value_under_srgb_direct_
    /// blend_space`'s own coverage): confirms the review's own cited
    /// regression numbers for real — a pre-fix hardcoded `BlendSpace::
    /// Linear` correction applied to an actual `SrgbDirect` target
    /// under-corrected this alpha, rendering ~`rgb(26,26,26)` over a dark
    /// `card_fill` backdrop instead of the correct, uncorrected
    /// ~`rgb(40,40,40)`. Computed here (not asserted against a magic
    /// literal pulled from the review comment verbatim) so a future
    /// change to `input`/`card_fill`'s own dark-theme values that shifts
    /// this target can't silently go unnoticed by a stale hardcoded
    /// expectation either.
    #[test]
    fn button_style_outline_active_fill_rendered_pixel_matches_the_reviews_cited_value_under_srgb_direct_blend_space(
    ) {
        let theme = WgpuTheme::dark();
        let bg = theme.tokens.card_fill;
        let outline = theme.button_style_for_blend_space(
            ButtonVariant::Outline,
            ButtonSize::Default,
            BlendSpace::SrgbDirect,
            bg,
        );
        // No linearization — `BlendSpace::SrgbDirect`'s own direct sRGB
        // blend, matching `components::button::blend_channel`'s
        // `SrgbDirect` arm.
        let rendered_255 = (outline.active_fill.r * outline.active_fill.a
            + bg.r * (1.0 - outline.active_fill.a))
            * 255.0;
        assert!(
            (rendered_255 - 40.0).abs() < 1.5,
            "a dark theme's Outline hover fill should render ~rgb(40,40,40) \
             on an EncodedUnorm/SrgbDirect target over a card_fill backdrop, \
             matching the #492 review's own cited regression value — got \
             {rendered_255}"
        );
    }

    #[test]
    fn button_style_outline_fills_resolve_against_the_real_backdrop_not_a_hardcoded_card_fill() {
        let theme = WgpuTheme::dark();
        assert_ne!(
            theme.tokens.card_fill, theme.tokens.surface,
            "fixture must actually distinguish the two backdrops for this \
             test to mean anything"
        );
        let on_card = theme.button_style_for_blend_space(
            ButtonVariant::Outline,
            ButtonSize::Default,
            BlendSpace::Linear,
            theme.tokens.card_fill,
        );
        let on_bare_page = theme.button_style_for_blend_space(
            ButtonVariant::Outline,
            ButtonSize::Default,
            BlendSpace::Linear,
            theme.tokens.surface,
        );
        assert_ne!(
            on_card.idle_fill.a, on_bare_page.idle_fill.a,
            "a Card backdrop and a bare-page backdrop must resolve to \
             visibly different idle fill alphas — the whole point of \
             threading a real backdrop through instead of hardcoding one"
        );
        assert_ne!(
            on_card.active_fill.a, on_bare_page.active_fill.a,
            "a Card backdrop and a bare-page backdrop must resolve to \
             visibly different hover fill alphas, same reasoning as idle's \
             own check above"
        );

        let default_style = theme.button_style(ButtonVariant::Outline, ButtonSize::Default);
        assert_eq!(
            default_style, on_card,
            "button_style's context-free default must still resolve exactly \
             like an explicit BlendSpace::Linear/tokens.card_fill call, so \
             every other call site in this module (none of which pass a \
             real blend_space/backdrop) keeps its pre-#492-review behavior"
        );
    }

    /// #509: `Secondary`'s hover must resolve to its own `secondary`
    /// token (dimmed, matching real shadcn's `hover:bg-secondary/80`),
    /// not `primary` — and must not change the label color on hover
    /// either (shadcn's `Secondary` has no `hover:text-*` class — the
    /// label stays `text-secondary-foreground` the whole time, mirrored
    /// here as `idle_label` reused verbatim for `active_label`). Unlike
    /// `Outline`, `Secondary`'s real recipe never mentions `accent` at
    /// all — not asserted via `accent != secondary` here, since
    /// `WgpuTheme::default()`'s own dark palette pins them to the same
    /// numbers (see `accent`'s own doc comment); `active_fill`'s exact
    /// `secondary.multiply_alpha(0.8)` shape is the assertion that
    /// actually distinguishes the two recipes.
    #[test]
    fn button_style_secondary_active_fill_resolves_to_dimmed_secondary_not_primary() {
        let theme = WgpuTheme::default();
        assert_ne!(
            theme.tokens.button_secondary_idle_fill, theme.tokens.primary,
            "fixture must actually distinguish the two tokens for this \
             test to mean anything"
        );
        let secondary = theme.button_style(ButtonVariant::Secondary, ButtonSize::Default);
        assert_eq!(
            secondary.active_fill,
            secondary.idle_fill.multiply_alpha(0.8)
        );
        assert_eq!(secondary.active_label, secondary.idle_label);
    }

    /// #509 review follow-up (caught in review): `active_fill` must dim
    /// `button_secondary_idle_fill` — the token `light_theme()` actually
    /// overrides, and the one `idle_fill` itself paints — not the raw
    /// `tokens.secondary` token directly. `light_theme()` never overrides
    /// `tokens.secondary` at all, so dimming that one would have silently
    /// repainted this hover in the dark theme's own `--secondary` gray even
    /// in light theme, the same shape of bug #504 fixed for `primary` one
    /// token family over. Asserts the invariant generically (same RGB
    /// before/after the dim, for whatever `idle_fill` and `secondary`
    /// happen to resolve to in *this* theme instance) rather than against a
    /// hand-picked numeric value, so it holds for both `WgpuTheme::default()`
    /// and `light_theme()` alike.
    #[test]
    fn button_style_secondary_active_fill_tracks_idle_fill_not_the_raw_secondary_token() {
        for theme in [WgpuTheme::default(), alt_theme()] {
            assert_ne!(
                theme.tokens.button_secondary_idle_fill, theme.tokens.secondary,
                "fixture must actually distinguish idle_fill from the raw \
                 token for this test to mean anything"
            );
            let secondary = theme.button_style(ButtonVariant::Secondary, ButtonSize::Default);
            assert_eq!(
                secondary.active_fill,
                theme.tokens.button_secondary_idle_fill.multiply_alpha(0.8),
                "active_fill must dim idle_fill, not tokens.secondary directly"
            );
        }
    }

    #[test]
    fn button_style_respects_size() {
        let theme = WgpuTheme::default();
        let sm = theme.button_style(ButtonVariant::Default, ButtonSize::Sm);
        let lg = theme.button_style(ButtonVariant::Default, ButtonSize::Lg);
        assert!(sm.corner_radius < lg.corner_radius);
    }

    /// #434: shadcn renders Button labels at `font-weight: 500`
    /// unconditionally — every variant/size combination must resolve
    /// `FontWeight::Medium`, not just the Default/Default pair other tests
    /// happen to exercise.
    #[test]
    fn button_style_label_is_always_medium_weight() {
        let theme = WgpuTheme::default();
        for variant in [
            ButtonVariant::Default,
            ButtonVariant::Destructive,
            ButtonVariant::Outline,
            ButtonVariant::Secondary,
            ButtonVariant::Ghost,
            ButtonVariant::Link,
        ] {
            for size in [
                ButtonSize::Default,
                ButtonSize::Sm,
                ButtonSize::Lg,
                ButtonSize::Icon,
            ] {
                let style = theme.button_style(variant, size);
                assert_eq!(
                    style.label_style.weight,
                    FontWeight::Medium,
                    "button_style({variant:?}, {size:?})'s label must be FontWeight::Medium"
                );
            }
        }
    }

    /// #506: `Button`'s label must paint at the same 14px/20px `text-sm`
    /// size [`WgpuTheme::input_text_style`] already resolves — not the
    /// smaller, unrelated 13px [`WgpuTheme::body_style`] flat default
    /// (pre-#506), which read visibly smaller than shadcn's 14px reference
    /// and disagreed with `WgpuLeafMeasure::measure_button`'s own 14px
    /// (`text_font_size_px`'s `TextVariant::Label` branch) measurement.
    #[test]
    fn button_style_label_font_size_matches_the_shared_text_sm_style() {
        let theme = WgpuTheme::default();
        for variant in [
            ButtonVariant::Default,
            ButtonVariant::Destructive,
            ButtonVariant::Outline,
            ButtonVariant::Secondary,
            ButtonVariant::Ghost,
            ButtonVariant::Link,
        ] {
            for size in [
                ButtonSize::Default,
                ButtonSize::Sm,
                ButtonSize::Lg,
                ButtonSize::Icon,
            ] {
                let style = theme.button_style(variant, size);
                assert_eq!(
                    style.label_style.font_size_px,
                    theme.input_text_style().font_size_px,
                    "button_style({variant:?}, {size:?})'s label must match the shared \
                     14px text-sm style, not its own hardcoded size"
                );
                assert_eq!(
                    style.label_style.font_size_px, 14.0,
                    "button_style({variant:?}, {size:?})'s label must be 14px"
                );
                assert_ne!(
                    style.label_style.font_size_px,
                    theme.body_style().font_size_px,
                    "button_style({variant:?}, {size:?})'s label must not fall back to \
                     the generic body_style()'s smaller 13px"
                );
            }
        }
    }

    #[test]
    fn text_variant_muted_is_dimmer_than_body() {
        let theme = WgpuTheme::default();
        let body = theme.text_style(TextVariant::Body);
        let muted = theme.text_style(TextVariant::Muted);
        // #1240: muted text is the `--muted-foreground` token, not the body
        // colour at a lower alpha (which blends in linear light).
        assert_eq!(muted.color, theme.tokens.muted_foreground);
        assert_eq!(muted.color.a, 1.0);
        assert!(muted.color.r > body.color.r, "lighter than near-black body");
    }

    #[test]
    fn card_selected_differs_from_card() {
        let theme = WgpuTheme::default();
        assert_ne!(theme.card().fill, theme.card_selected().fill);
    }

    /// #507 regression pin: `card_shadow`'s shipped blur/spread/alpha/
    /// offset, asserted in a plain (non-`gpu-tests`) unit test so a future
    /// edit can't silently drift the token's magnitude back toward #430's
    /// pre-#507 overtune without a CPU-only test catching it immediately
    /// — `render::card_shadow_vector_gpu`'s own pixel-level tests pin the
    /// same values' real on-screen effect, but only run under `gpu-tests
    /// + slug` on CI's Lavapipe runner.
    #[test]
    fn card_shadow_token_is_pinned_to_the_issues_literal_css_numbers() {
        let theme = WgpuTheme::default();
        assert_eq!(
            theme.tokens.card_shadow,
            [
                // shadcn's real `shadow-sm` (`crates/web/src/styles.css`'s
                // `.card` rule), layer 1: `0 1px 3px 0 rgb(0 0 0 / 0.1)`.
                ShadowStyle {
                    color: Color::rgba(0.0, 0.0, 0.0, 0.1),
                    blur_radius: 3.0,
                    spread: 0.0,
                    offset_x: 0.0,
                    offset_y: 1.0,
                },
                // Layer 2: `0 1px 2px -1px rgb(0 0 0 / 0.1)` — the
                // negative `spread` #516's `shadow_vertices` fix threads
                // through unclamped.
                ShadowStyle {
                    color: Color::rgba(0.0, 0.0, 0.0, 0.1),
                    blur_radius: 2.0,
                    spread: -1.0,
                    offset_x: 0.0,
                    offset_y: 1.0,
                },
            ]
        );
    }

    /// #415: `card()`'s own list-row / inspector-row resolver must keep its
    /// pre-#415 "no shadow" contract; `card_elevated()` — the semantic
    /// shadcn `Card` resolver — must set the dedicated `card_shadow` token
    /// (#516: both of its two layers), and otherwise match `card()`'s
    /// geometry exactly.
    #[test]
    fn card_elevated_adds_the_card_shadow_token_and_nothing_else() {
        let theme = WgpuTheme::dark();
        assert_eq!(theme.card().shadow, None);
        let shadows = theme
            .card_elevated()
            .shadow
            .expect("card_elevated always sets a shadow");
        // #442: the dark theme's `surface` is near-black, so each
        // elevation-shadow layer must resolve to a *derived* white
        // overlay, not `card_shadow`'s own stored (light-theme-tuned)
        // black literal — see `elevation_shadow_color`. Both layers share
        // the same token alpha (`0.1`), so both resolve to the same
        // derived alpha too; computed directly from
        // `elevation_shadow_color` rather than a hand-derived literal, so
        // this doesn't drift out of sync with that function's own
        // calibration math.
        let expected_alpha = elevation_shadow_color(theme.tokens.surface, 0.1).a;
        for (shadow, token) in shadows.iter().zip(theme.tokens.card_shadow.iter()) {
            assert_eq!(shadow.color.r, 1.0);
            assert_eq!(shadow.color.g, 1.0);
            assert_eq!(shadow.color.b, 1.0);
            assert_eq!(
                shadow.color.a, expected_alpha,
                "card_elevated()'s derived white-overlay alpha must match \
                 elevation_shadow_color's own output for this layer's alpha"
            );
            assert_eq!(shadow.blur_radius, token.blur_radius);
            assert_eq!(shadow.spread, token.spread);
            // #507: the directional offset is carried through verbatim too
            // — `card_elevated` re-derives only `color`, never `offset_x`/
            // `offset_y`.
            assert_eq!(shadow.offset_x, token.offset_x);
            assert_eq!(shadow.offset_y, token.offset_y);
            assert_eq!(
                shadow.offset_y, 1.0,
                "card_shadow must ship shadcn shadow-sm's 1px downward offset"
            );
        }
        // #1270: the corner radius is the Card recipe's (`rounded-xl`), the
        // one field that deliberately differs from `card()`'s shared one.
        assert_eq!(
            CardStyle {
                shadow: None,
                corner_radius: theme.card().corner_radius,
                ..theme.card_elevated()
            },
            theme.card(),
            "card_elevated must match card()'s own fill/stroke exactly"
        );
    }

    /// #505: `ScrollArea`'s container chrome must stroke a nonzero-radius
    /// border — the regression this issue fixes was no border/corner
    /// rounding being painted at all — matching `card()`'s own border
    /// token/width/radius exactly, but with a fully transparent fill so
    /// the box paints no background of its own (shadcn's reference
    /// `ScrollArea` has none).
    #[test]
    fn scroll_area_container_strokes_a_nonzero_radius_border_with_no_fill() {
        let theme = WgpuTheme::default();
        let container = theme.scroll_area_container();
        assert_eq!(container.fill, Color::TRANSPARENT);
        assert!(
            container.corner_radius > 0.0,
            "scroll_area_container must round its corners, got {}",
            container.corner_radius
        );
        assert_eq!(
            CardStyle {
                fill: Color::TRANSPARENT,
                ..theme.card()
            },
            container,
            "scroll_area_container must match card()'s own stroke/corner_radius exactly"
        );
    }

    /// #442: swap `surface` to a light-theme value (mirroring
    /// `examples/shadcn-parity`'s own `canvas_demo::light_theme`) and the
    /// elevation shadow must flip back to #430's already-correct black
    /// overlay — proving the derivation is genuinely surface-aware, not a
    /// one-off hardcoded flip for the default dark palette alone.
    #[test]
    fn card_elevated_shadow_flips_to_black_on_a_light_surface() {
        let mut theme = WgpuTheme::default();
        theme.tokens.surface = Color::rgba(0.98, 0.98, 0.97, 1.0);
        let shadows = theme
            .card_elevated()
            .shadow
            .expect("card_elevated always sets a shadow");
        for (shadow, token) in shadows.iter().zip(theme.tokens.card_shadow.iter()) {
            // #1270: the painter scales `color.a` by `SHADOW_PAINT_OPACITY`,
            // so the resolved alpha undoes it to paint the token's CSS alpha.
            assert_eq!(
                shadow.color,
                Color::rgba(0.0, 0.0, 0.0, token.color.a / SHADOW_PAINT_OPACITY)
            );
        }
    }

    /// #1270: the Card's shadow is solved for the target's blend space the way
    /// a translucent border is: unchanged on `SrgbDirect` and for the dark
    /// theme's tonal overlay, heavier on `Linear` so the painted result is
    /// the browser's sRGB composite.
    #[test]
    fn card_shadow_is_solved_per_blend_space() {
        let white = Color::rgba(1.0, 1.0, 1.0, 1.0);
        let layers = WgpuTheme::light().card_elevated().shadow.unwrap();
        assert_eq!(
            card_shadow_for_blend_space(layers, white, BlendSpace::SrgbDirect),
            layers
        );
        let linear = card_shadow_for_blend_space(layers, white, BlendSpace::Linear);
        for (solved, css) in linear.iter().zip(layers) {
            assert!(solved.color.a > css.color.a * 1.5, "{:?}", solved.color);
            assert_eq!(
                (solved.blur_radius, solved.spread),
                (css.blur_radius, css.spread)
            );
        }
        let dark = WgpuTheme::dark().card_elevated().shadow.unwrap();
        let backdrop = WgpuTheme::dark().tokens.surface;
        assert_eq!(
            card_shadow_for_blend_space(dark, backdrop, BlendSpace::Linear),
            dark
        );
    }

    /// #1270: the semantic Card's resolved radius and shadow geometry are the
    /// `mikui-style` Card recipe's, in both themes (the dark theme's tonal
    /// overlay changes only the colour). Alpha is checked as painted:
    /// `color.a * SHADOW_PAINT_OPACITY` is the recipe's CSS alpha on the light
    /// theme.
    #[test]
    fn card_elevated_resolves_the_mikui_style_card_recipe() {
        let recipe = mikui_style::card();
        for (name, theme) in [("light", WgpuTheme::light()), ("dark", WgpuTheme::dark())] {
            let style = theme.card_elevated();
            assert_eq!(style.corner_radius, recipe.radius, "{name} radius");
            assert_eq!(style.corner_radius, 14.0, "{name} radius is rounded-xl");
            let layers = style.shadow.expect("the Card always has a shadow");
            for (layer, spec) in layers.iter().zip(recipe.shadow) {
                assert_eq!(layer.offset_x, spec.offset_x, "{name} offset_x");
                assert_eq!(layer.offset_y, spec.offset_y, "{name} offset_y");
                assert_eq!(layer.blur_radius, spec.blur, "{name} blur");
                assert_eq!(layer.spread, spec.spread, "{name} spread");
            }
            if name == "light" {
                for (layer, spec) in layers.iter().zip(recipe.shadow) {
                    assert_eq!(layer.color.r, spec.color[0]);
                    assert_eq!(layer.color.g, spec.color[1]);
                    assert_eq!(layer.color.b, spec.color[2]);
                    let painted = layer.color.a * SHADOW_PAINT_OPACITY;
                    assert!((painted - spec.color[3]).abs() < 1e-6, "painted {painted}");
                }
            }
        }
        // The shared radius token is untouched.
        assert_eq!(WgpuTheme::light().card().corner_radius, 8.0);
    }

    #[test]
    fn floating_shadow_preserves_a_custom_token_color() {
        for color in [
            Color::rgba(0.2, 0.3, 0.5, 0.38),
            Color::rgba(0.0, 0.0, 0.0, 0.38),
            Color::rgba(0.0, 0.0, 0.0, 0.8),
            WgpuTheme::dark().tokens.shadow.color,
            Color::TRANSPARENT,
        ] {
            for mut theme in [WgpuTheme::light(), WgpuTheme::dark()] {
                theme.tokens.shadow.color = color;
                for shadow in [
                    theme.panel_style().shadow,
                    theme.panel_compact().shadow,
                    theme.glass_panel_style().shadow,
                    theme.toast_style(ToastVariant::Info).shadow,
                ] {
                    assert_eq!(shadow, theme.tokens.shadow);
                }
            }
        }
    }

    #[test]
    fn built_in_palettes_supply_floating_shadows() {
        let dark = WgpuTheme::dark();
        let halo = dark.tokens.shadow.color;
        assert_eq!([halo.r, halo.g, halo.b], [1.0; 3]);
        assert!(halo.a > 0.01);
        let light = WgpuTheme::default();
        assert_eq!(light.tokens.shadow.color, Color::rgba(0.0, 0.0, 0.0, 0.38));
        for theme in [light, dark] {
            assert_eq!(theme.panel_style().shadow, theme.tokens.shadow);
            assert_eq!(theme.panel_compact().shadow, theme.tokens.shadow);
            assert_eq!(theme.glass_panel_style().shadow, theme.tokens.shadow);
            assert_eq!(
                theme.toast_style(ToastVariant::Info).shadow,
                theme.tokens.shadow
            );
        }
    }

    /// Post-#465 regression (independent review, fast-follow): the dark
    /// branch of `elevation_shadow_color` ignored `alpha` entirely, always
    /// deriving from a hardcoded nominal value — a theme could never
    /// disable the dark-theme shadow via `alpha == 0.0`, unlike the light
    /// branch (`card_elevated_shadow_flips_to_black_on_a_light_surface`
    /// above), which already respects it directly.
    #[test]
    fn card_elevated_shadow_is_fully_transparent_when_alpha_is_zero_on_a_dark_surface() {
        let mut theme = WgpuTheme::default();
        for layer in &mut theme.tokens.card_shadow {
            layer.color.a = 0.0;
        }
        let shadows = theme
            .card_elevated()
            .shadow
            .expect("card_elevated always sets a shadow");
        for shadow in &shadows {
            assert_eq!(
                shadow.color.a, 0.0,
                "alpha=0 must fully disable the dark-theme shadow overlay, not \
                 just shrink it to the near-invisible default — got {}",
                shadow.color.a
            );
        }
    }

    /// Same regression: a non-default `alpha` must actually move the
    /// dark-branch overlay's strength, monotonically with `alpha`, instead
    /// of pinning it to the value calibrated at `elevation_shadow_color`'s
    /// own `CALIBRATION_ALPHA` (`0.35`) regardless of what's passed in.
    /// `0.35` below is that calibration point, not `card_shadow`'s current
    /// shipped default (`0.1` per layer as of #516) — this test overrides
    /// both layers' `color.a` explicitly on every call, so it exercises
    /// the function at three fixed probe alphas independent of whatever
    /// the token currently defaults to.
    #[test]
    fn card_elevated_shadow_alpha_moves_the_overlay_strength_on_a_dark_surface() {
        let alpha_at = |alpha: f32| {
            let mut theme = WgpuTheme::default();
            for layer in &mut theme.tokens.card_shadow {
                layer.color.a = alpha;
            }
            theme
                .card_elevated()
                .shadow
                .expect("card_elevated always sets a shadow")[0]
                .color
                .a
        };

        let default_alpha = alpha_at(0.35);
        let halved = alpha_at(0.175);
        let doubled = alpha_at(0.7);

        assert!(
            halved > 0.0 && halved < default_alpha,
            "halving card_shadow's alpha token must weaken (but not zero \
             out) the derived dark-theme overlay too — default \
             {default_alpha}, halved-input {halved}"
        );
        assert!(
            doubled > default_alpha,
            "doubling card_shadow's alpha token must strengthen the \
             derived dark-theme overlay too — default {default_alpha}, \
             doubled-input {doubled}"
        );
    }

    /// Rough perceptual luma — enough to catch dark-label-on-dark-fill bugs
    /// without pulling in a real sRGB → linear pipeline for tests.
    fn luma(color: Color) -> f32 {
        0.2126 * color.r + 0.7152 * color.g + 0.0722 * color.b
    }

    #[test]
    fn button_active_label_contrasts_with_active_fill() {
        // Regression: the Ghost variant used to resolve `active_label` to
        // `tokens.surface`, which is dark — putting dark text on the dark
        // `active_fill`. The collapsed explorer toggle's "+" became unreadable.
        // Every variant's active_label must land on the opposite side of
        // mid-luma from its active_fill.
        let theme = WgpuTheme::default();
        for variant in [
            ButtonVariant::Default,
            ButtonVariant::Destructive,
            ButtonVariant::Outline,
            ButtonVariant::Secondary,
            ButtonVariant::Ghost,
        ] {
            let style = theme.button_style(variant, ButtonSize::Default);
            let fill_luma = luma(style.active_fill);
            let label_luma = luma(style.active_label);
            assert!(
                (fill_luma - label_luma).abs() > 0.25,
                "{variant:?}: active label luma {label_luma:.3} too close to fill luma {fill_luma:.3}"
            );
        }
    }

    /// An alternative palette and spacing scale. Lives only in this test
    /// module: issue #205 asks for the swap *mechanism*, not a second
    /// built-in palette, so this "neon" set is never exposed as public API.
    fn alt_theme() -> WgpuTheme {
        let spacing = SpacingTokens {
            stroke_width_hairline: 2.0,
            radius_tight: 1.0,
            radius_compact: 2.0,
            radius_card: 3.0,
            radius_relaxed: 5.0,
            radius_swatch: 1.0,
            radius_panel: 7.0,
            padding_panel: 9.0,
            radius_panel_roomy: 11.0,
            padding_panel_roomy: 13.0,
            blur_radius_glass: 17.0,
            button_height: 40.0,
            button_padding_x: 20.0,
            input_height: 48.0,
            ..spacing_tokens()
        };
        let tokens = ThemeTokens {
            primary: Color::rgba(0.10, 0.50, 0.90, 1.0),
            primary_foreground: Color::rgba(1.0, 1.0, 1.0, 1.0),
            primary_ring: Color::rgba(0.20, 0.60, 1.0, 1.0),
            muted: Color::rgba(0.85, 0.85, 0.90, 1.0),
            muted_foreground: Color::rgba(0.10, 0.10, 0.15, 1.0),
            surface: Color::rgba(0.95, 0.95, 0.98, 1.0),
            surface_foreground: Color::rgba(0.05, 0.05, 0.08, 1.0),
            border: Color::rgba(0.60, 0.60, 0.65, 1.0),
            destructive: Color::rgba(0.95, 0.10, 0.10, 1.0),
            destructive_foreground: Color::rgba(1.0, 1.0, 1.0, 1.0),
            secondary: Color::rgba(0.80, 0.80, 0.85, 1.0),
            secondary_foreground: Color::rgba(0.05, 0.05, 0.10, 1.0),
            accent: Color::rgba(0.75, 0.80, 0.95, 1.0),
            accent_foreground: Color::rgba(0.05, 0.05, 0.10, 1.0),
            success: Color::rgba(0.10, 0.80, 0.30, 1.0),
            success_foreground: Color::rgba(1.0, 1.0, 1.0, 1.0),
            warning: Color::rgba(0.95, 0.60, 0.05, 1.0),
            warning_foreground: Color::rgba(0.0, 0.0, 0.0, 1.0),
            popover_colors: None,
            card_fill: Color::rgba(0.90, 0.92, 0.97, 1.0),
            card_border: Color::rgba(0.55, 0.55, 0.60, 1.0),
            body_foreground: Color::rgba(0.15, 0.15, 0.20, 1.0),
            button_default_idle_fill: Color::rgba(0.70, 0.75, 0.90, 1.0),
            button_default_idle_label: Color::rgba(0.02, 0.02, 0.05, 1.0),
            button_default_active_fill: Color::rgba(0.40, 0.45, 0.70, 1.0),
            button_default_active_label: Color::rgba(0.95, 0.97, 1.0, 1.0),
            button_secondary_idle_fill: Color::rgba(0.65, 0.68, 0.80, 1.0),
            button_ghost_idle_fill: Color::rgba(0.88, 0.90, 0.95, 1.0),
            button_ghost_active_fill: Color::rgba(0.55, 0.60, 0.80, 1.0),
            caption_on_primary: Color::rgba(1.0, 1.0, 1.0, 1.0),
            card_selected_fill: Color::rgba(0.75, 0.80, 0.95, 1.0),
            input: Color::rgba(0.70, 0.73, 0.85, 1.0),
            input_idle_fill_opacity: 0.5,
            input_focus_stroke: Color::rgba(0.20, 0.60, 1.0, 1.0),
            input_selection_fill: Color::rgba(0.10, 0.50, 0.90, 1.0),
            input_invalid_focus_ring_alpha: 0.3,
            surface_sunken: Color::rgba(0.80, 0.82, 0.90, 1.0),
            scrollbar_track: Color::rgba(0.75, 0.75, 0.80, 1.0),
            swatch_stroke: Color::rgba(0.30, 0.30, 0.35, 1.0),
            backdrop: Color::rgba(0.05, 0.05, 0.10, 0.70),
            glass_tint: Color::rgba(0.40, 0.45, 0.60, 0.30),
            glass_solid_fill: Color::rgba(0.88, 0.90, 0.95, 1.0),
            shadow: ShadowStyle {
                color: Color::rgba(0.20, 0.20, 0.30, 0.50),
                blur_radius: 6.0,
                spread: 2.0,
                offset_x: 0.0,
                offset_y: 0.0,
            },
            // #516: two elements now — this `alt_theme` test fixture just
            // needs to differ from `default()`'s own two layers, not match
            // any real CSS value.
            card_shadow: [
                ShadowStyle {
                    color: Color::rgba(0.20, 0.20, 0.30, 0.25),
                    blur_radius: 3.0,
                    spread: 1.0,
                    offset_x: 0.0,
                    offset_y: 0.0,
                },
                ShadowStyle {
                    color: Color::rgba(0.20, 0.20, 0.30, 0.20),
                    blur_radius: 2.0,
                    spread: -0.5,
                    offset_x: 0.0,
                    offset_y: 0.0,
                },
            ],
            spacing,
        };
        WgpuTheme { tokens }
    }

    /// Acceptance criterion #205.2: swapping the active `ThemeTokens` must
    /// change every resolver's output with no code change at the call
    /// site — the same `button_style`/`badge_style`/… functions, called
    /// with a different `WgpuTheme`, must paint differently.
    #[test]
    fn swapping_token_set_changes_every_resolver_output() {
        let default_theme = WgpuTheme::default();
        let swapped = alt_theme();
        assert_ne!(
            default_theme, swapped,
            "the two token sets must actually differ"
        );

        assert_ne!(default_theme.panel_style(), swapped.panel_style());
        assert_ne!(default_theme.panel_compact(), swapped.panel_compact());
        assert_ne!(
            default_theme.glass_panel_style(),
            swapped.glass_panel_style()
        );
        assert_ne!(default_theme.title_style(), swapped.title_style());
        assert_ne!(default_theme.body_style(), swapped.body_style());
        assert_ne!(default_theme.card(), swapped.card());
        assert_ne!(default_theme.card_selected(), swapped.card_selected());
        assert_ne!(default_theme.slider(), swapped.slider());
        assert_ne!(default_theme.progress_bar(), swapped.progress_bar());
        assert_ne!(default_theme.counter_chip(), swapped.counter_chip());
        assert_ne!(default_theme.toggle(), swapped.toggle());
        assert_ne!(default_theme.segmented_select(), swapped.segmented_select());
        assert_ne!(default_theme.input(true), swapped.input(true));
        assert_ne!(default_theme.input(false), swapped.input(false));
        assert_ne!(default_theme.scrollbar(), swapped.scrollbar());
        assert_ne!(default_theme.swatch(), swapped.swatch());

        for variant in [
            ButtonVariant::Default,
            ButtonVariant::Destructive,
            ButtonVariant::Outline,
            ButtonVariant::Secondary,
            ButtonVariant::Ghost,
            ButtonVariant::Link,
        ] {
            for size in [
                ButtonSize::Default,
                ButtonSize::Sm,
                ButtonSize::Lg,
                ButtonSize::Icon,
            ] {
                assert_ne!(
                    default_theme.button_style(variant, size),
                    swapped.button_style(variant, size),
                    "button_style({variant:?}, {size:?}) did not change on swap"
                );
            }
        }

        for variant in [
            BadgeVariant::Default,
            BadgeVariant::Destructive,
            BadgeVariant::Outline,
            BadgeVariant::Secondary,
            BadgeVariant::Ghost,
            BadgeVariant::Link,
        ] {
            for size in [BadgeSize::Default, BadgeSize::Sm] {
                assert_ne!(
                    default_theme.badge_style(variant, size),
                    swapped.badge_style(variant, size),
                    "badge_style({variant:?}, {size:?}) did not change on swap"
                );
            }
        }

        for variant in [
            TextVariant::Heading,
            TextVariant::Subheading,
            TextVariant::Body,
            TextVariant::Muted,
            TextVariant::Caption,
        ] {
            assert_ne!(
                default_theme.text_style(variant),
                swapped.text_style(variant),
                "text_style({variant:?}) did not change on swap"
            );
            assert_ne!(
                default_theme.text_style_active(variant),
                swapped.text_style_active(variant),
                "text_style_active({variant:?}) did not change on swap"
            );
        }
    }

    /// #480: `ButtonVariant::Default`'s hover/pressed fill+label must
    /// resolve from the dedicated `button_default_active_fill`/
    /// `_active_label` tokens, not a flat reuse of `primary`/
    /// `primary_foreground` — the bug this split fixes. `alt_theme` sets
    /// the two pairs to genuinely different colors, so a resolver that
    /// regressed back to reading `primary`/`primary_foreground` directly
    /// would be caught here even though both are still plain `Color`
    /// fields of the same theme.
    #[test]
    fn default_button_active_fill_and_label_come_from_their_own_tokens_not_primary() {
        let theme = alt_theme();
        let style = theme.button_style(ButtonVariant::Default, ButtonSize::Default);
        assert_eq!(style.active_fill, theme.tokens.button_default_active_fill);
        assert_ne!(
            style.active_fill, theme.tokens.primary,
            "must not fall back to the raw `primary` token"
        );
        assert_eq!(style.active_label, theme.tokens.button_default_active_label);
        assert_ne!(
            style.active_label, theme.tokens.primary_foreground,
            "must not fall back to the raw `primary_foreground` token"
        );
    }

    /// Regression (Codex round 1 on #205/PR #238): an earlier revision
    /// cached `panel` / `title_style` / `body_style` as plain `WgpuTheme`
    /// fields, computed once in `Default::default()`. Mutating only
    /// `theme.tokens` — the obvious way to "swap just the colors/spacing"
    /// — left those three stale, because nothing re-derived them. Unlike
    /// `swapping_token_set_changes_every_resolver_output` above (which
    /// swaps in a whole second `WgpuTheme` built the same way `Default`
    /// builds one), this test mutates `tokens` *in place* on a single
    /// theme, exactly as the review reproduced it, and must see every
    /// dependent style change.
    #[test]
    fn mutating_only_tokens_keeps_derived_styles_in_sync() {
        let mut theme = WgpuTheme::default();
        let before_body_color = theme.body_style().color;
        let before_title_color = theme.title_style().color;
        let before_panel_padding = theme.panel_compact().padding;

        theme.tokens.body_foreground = Color::rgba(0.0, 1.0, 0.0, 1.0);
        theme.tokens.surface_foreground = Color::rgba(1.0, 0.0, 1.0, 1.0);
        theme.tokens.spacing.padding_panel = 42.0;

        assert_ne!(
            theme.body_style().color,
            before_body_color,
            "body_style() must re-derive from the mutated body_foreground token"
        );
        // #1240: the token's own colour, with no extra alpha multiplier.
        assert_eq!(theme.body_style().color, theme.tokens.body_foreground);

        assert_ne!(
            theme.title_style().color,
            before_title_color,
            "title_style() must re-derive from the mutated surface_foreground token"
        );
        assert_eq!(theme.title_style().color, theme.tokens.surface_foreground);

        assert_ne!(
            theme.panel_compact().padding,
            before_panel_padding,
            "panel_compact() must re-derive from the mutated spacing.padding_panel token"
        );
        assert_eq!(theme.panel_compact().padding, Insets::all(42.0));
    }

    #[test]
    fn toast_style_flips_fill_on_variant() {
        let theme = WgpuTheme::default();
        let info = theme.toast_style(ToastVariant::Info);
        let destructive = theme.toast_style(ToastVariant::Destructive);
        let warning = theme.toast_style(ToastVariant::Warning);
        let success = theme.toast_style(ToastVariant::Success);
        assert_ne!(info.fill, destructive.fill);
        assert_ne!(info.fill, warning.fill);
        assert_ne!(info.fill, success.fill);
        assert_eq!(destructive.fill, theme.tokens.destructive);
        assert_eq!(destructive.label_color, theme.tokens.destructive_foreground);
    }

    #[test]
    fn dialog_backdrop_is_translucent_and_distinct_from_the_panel_fill() {
        let theme = WgpuTheme::default();
        let style = theme.dialog();
        assert!(
            style.backdrop.a > 0.0 && style.backdrop.a < 1.0,
            "a backdrop that's fully opaque or fully transparent can't dim without hiding"
        );
        assert_ne!(style.backdrop, style.panel.fill);
    }

    #[test]
    fn dialog_derives_live_from_tokens_like_every_other_resolver() {
        let mut theme = WgpuTheme::default();
        let before = theme.dialog().backdrop;
        theme.tokens.backdrop = Color::rgba(1.0, 0.0, 0.0, 0.5);
        assert_ne!(theme.dialog().backdrop, before);
    }

    #[test]
    fn glass_panel_solid_fill_is_fully_opaque() {
        // #251 review: this is the "reduce transparency" / low-quality
        // accessibility fallback — background content must not remain
        // visible through it, so its alpha must be exactly 1.0, unlike
        // `glass_tint` (the blur-mode mix color), which is deliberately
        // translucent.
        let theme = WgpuTheme::default();
        let style = theme.glass_panel_style();
        assert_eq!(
            style.solid_fill.a, 1.0,
            "glass_solid_fill must be fully opaque"
        );
        assert!(
            style.tint.a < 1.0,
            "glass_tint is the blur-mode mix color and must stay translucent"
        );
    }

    /// #549 review: `light()`'s `glass_solid_fill` once stayed `dark()`'s
    /// near-black literal (the pre-#549 `examples/shadcn-parity` fixture
    /// never overrode `glass_tint`/`glass_solid_fill` either, silently
    /// inheriting whatever `WgpuTheme::default()` was — always dark, until
    /// this PR), painting near-black `title_style`/`body_style` text on a
    /// near-black `GlassMode::Solid` panel under the new light default
    /// (e.g. `host-embed-wgpu`'s pause/settings overlay). WCAG's relative-
    /// luminance contrast ratio over both themes' real token values is a
    /// cheap, theme-palette-agnostic guard against this whole bug class
    /// recurring for any token pair rendered on top of each other.
    fn wcag_contrast_ratio(a: Color, b: Color) -> f32 {
        mikui_color::contrast_ratio(a.into(), b.into())
    }

    /// `fg` composited over `bg` the way this renderer actually paints it —
    /// in **linear** light (ADR 0006's own blend-space contract), not a
    /// naive sRGB-space lerp — then re-encoded to sRGB so
    /// [`wcag_contrast_ratio`] (which expects display-space channels, same
    /// as its own callers' other inputs) can compare the *painted* result
    /// against `bg`, not `fg`'s own undiminished color. Composite-blind
    /// contrast math would pass a translucent `fg` that reads fine at full
    /// alpha but washes out once actually blended at its real alpha.
    fn composite_over(fg: Color, bg: Color) -> Color {
        let blend = |fg_c: f32, bg_c: f32| -> f32 {
            let out_linear = crate::types::srgb_to_linear(fg_c) * fg.a
                + crate::types::srgb_to_linear(bg_c) * (1.0 - fg.a);
            crate::types::linear_to_srgb(out_linear)
        };
        Color::rgba(blend(fg.r, bg.r), blend(fg.g, bg.g), blend(fg.b, bg.b), 1.0)
    }

    #[test]
    fn glass_solid_fill_contrasts_with_its_own_themes_text() {
        const WCAG_AA_NORMAL_TEXT: f32 = 4.5;
        for theme in [WgpuTheme::light(), WgpuTheme::dark()] {
            let solid_fill = theme.glass_panel_style().solid_fill;
            for (label, text_color) in [
                ("title_style", theme.title_style().color),
                ("body_style", theme.body_style().color),
            ] {
                let painted = composite_over(text_color, solid_fill);
                let ratio = wcag_contrast_ratio(solid_fill, painted);
                assert!(
                    ratio >= WCAG_AA_NORMAL_TEXT,
                    "{label}'s text color (composited at its own alpha) must contrast with \
                     glass_solid_fill (got ratio {ratio}, need >= {WCAG_AA_NORMAL_TEXT})"
                );
            }
        }
    }

    /// #549 follow-up review: `caption_on_primary` was a flat literal
    /// shared between `dark()`/`light()` that happened to contrast with
    /// `dark()`'s own `primary` (near-white) but not `light()`'s (near-
    /// black) — the same bug class `glass_solid_fill_contrasts_with_its_
    /// own_themes_text` guards against, but for a *different* token pair,
    /// so it needs its own guard. Covers both themes, not just the one that
    /// broke, so a future change to either side can't silently regress the
    /// other the same way again. Composites `text_style_active(Caption)`'s
    /// real painted color (`caption_on_primary.with_alpha(0.85)`, not the
    /// raw token) over `primary`, matching how a reviewer actually measured
    /// this regression (dark: ~4.74:1; light, pre-fix: ~1.02:1) — the raw,
    /// uncomposited token pair reads a much wider (and misleadingly safe)
    /// margin than what's actually painted.
    #[test]
    fn caption_on_primary_contrasts_with_primary_in_both_themes() {
        const WCAG_AA_NORMAL_TEXT: f32 = 4.5;
        for theme in [WgpuTheme::light(), WgpuTheme::dark()] {
            let primary = theme.tokens.primary;
            let caption = theme.text_style_active(TextVariant::Caption).color;
            let painted = composite_over(caption, primary);
            let ratio = wcag_contrast_ratio(primary, painted);
            assert!(
                ratio >= WCAG_AA_NORMAL_TEXT,
                "caption_on_primary (composited at its own alpha) must contrast with primary \
                 (got ratio {ratio}, need >= {WCAG_AA_NORMAL_TEXT})"
            );
        }
    }

    /// #433: the idle (unfocused) `Input` fill must be a faint tint, not
    /// `surface_sunken` (a distinct, visibly-colored sunken-surface tone
    /// the slider/progress-bar track also uses). Its alpha starts from
    /// `color-mix(in oklab, var(--input) 30%, transparent)` *scaling*
    /// `--input`'s own alpha (0.15 in the pinned dark palette) — but a
    /// later review (#433) found that nominal alpha renders visibly
    /// brighter than shadcn's own sRGB-composited look once run through
    /// this renderer's linear blend, so [`WgpuTheme::input`] corrects it via
    /// [`crate::types::linear_alpha_for_srgb_blend`] rather than using
    /// `0.15 * 0.30` directly — hence the `<` here, not `==`.
    #[test]
    fn input_idle_fill_is_a_faint_tint_not_surface_sunken() {
        let theme = WgpuTheme::dark();
        let idle = theme.input(false);
        assert_ne!(idle.fill, theme.tokens.surface_sunken);
        assert_eq!(idle.fill.r, theme.tokens.input.r);
        assert_eq!(idle.fill.g, theme.tokens.input.g);
        assert_eq!(idle.fill.b, theme.tokens.input.b);
        assert!(
            idle.fill.a > 0.0 && idle.fill.a < theme.tokens.input.a * 0.30,
            "the linear-blend-corrected alpha must stay positive but land \
             under the naive 30%-of-input-alpha mix (which overshoots once \
             linear-blended), got {}",
            idle.fill.a
        );
        assert!(
            idle.fill.a < 0.1,
            "the corrected alpha must stay faint (<0.1 alpha), got {}",
            idle.fill.a
        );
    }

    /// #433 review: shadcn's real `Input` recipe is `bg-transparent
    /// dark:bg-input/30` — the tint only applies in dark mode; a light
    /// theme's idle fill must be fully transparent, not a lighter version
    /// of the same tint. `WgpuTheme` has no light/dark flag, so a theme
    /// expresses "I'm light, skip the tint" via
    /// `tokens.input_idle_fill_opacity = 0.0` (mirroring
    /// `examples/shadcn-parity`'s `light_theme()`) — this must zero the
    /// fill's alpha while leaving the stroke (shared, full-strength
    /// `border-input` in both light and dark) untouched.
    #[test]
    fn input_idle_fill_opacity_zero_makes_the_fill_fully_transparent() {
        let mut theme = WgpuTheme::dark();
        let backdrop = theme.tokens.surface;
        let dark_stroke = theme
            .input_and_blend_space(false, BlendSpace::SrgbDirect, backdrop)
            .stroke;
        theme.tokens.input_idle_fill_opacity = 0.0;
        let idle = theme.input(false);
        assert_eq!(
            idle.fill.a, 0.0,
            "a light theme's idle fill must be fully transparent, not a \
             lighter tint"
        );
        // #1240: on `SrgbDirect` the stroke is the CSS token itself and so
        // does not depend on the fill; a `Linear` target solves its alpha
        // against whatever fill sits under the border (none here).
        assert_eq!(
            theme
                .input_and_blend_space(false, BlendSpace::SrgbDirect, backdrop)
                .stroke,
            dark_stroke,
            "input_idle_fill_opacity must only affect the fill — the \
             border-input stroke is shared, full-strength, in both modes"
        );
    }

    /// #433 review: the dark palette's `input_idle_fill_opacity` must stay
    /// `1.0` so this fix doesn't change dark mode's own already-corrected
    /// behavior.
    #[test]
    fn dark_theme_keeps_idle_fill_at_full_opacity() {
        assert_eq!(WgpuTheme::dark().tokens.input_idle_fill_opacity, 1.0);
    }

    /// #520: `input_focus_stroke` must default to `primary_ring`'s value,
    /// matching real shadcn's dark-mode `focus-visible:border-ring` recipe
    /// and every other focus-visible resolver in this file — not `primary`
    /// directly, the pre-#520 default #424 pinned (that pairing was a
    /// higher-contrast, non-shadcn gray, documented as a known divergence).
    #[test]
    fn default_theme_input_focus_stroke_matches_primary_ring() {
        let tokens = WgpuTheme::default().tokens;
        assert_eq!(tokens.input_focus_stroke, tokens.primary_ring);
        assert_ne!(
            tokens.input_focus_stroke, tokens.primary,
            "the dark default must no longer reuse primary directly (#424's \
             pre-#520 divergence from shadcn's --ring)"
        );
    }

    /// #424: a focused `TextField`'s `stroke` must track
    /// `tokens.input_focus_stroke`, not `tokens.primary` directly — the
    /// whole point of the split is that a theme (e.g.
    /// `examples/shadcn-parity`'s `light_theme()`) can override just the
    /// focus-stroke color without recoloring `primary`'s many other
    /// consumers (progress/slider fill, switch "on" state, checkbox fill,
    /// segmented-control active label).
    #[test]
    fn input_active_stroke_tracks_input_focus_stroke_not_primary() {
        let mut theme = WgpuTheme::default();
        theme.tokens.input_focus_stroke = Color::rgba(0.2, 0.2, 0.2, 1.0);
        let active = theme.input(true);
        assert_eq!(active.stroke, theme.tokens.input_focus_stroke);
        assert_ne!(
            active.stroke, theme.tokens.primary,
            "overriding input_focus_stroke alone must change the focused \
             stroke even though primary is untouched"
        );
    }

    /// #503: typed text must resolve to a different color than the
    /// placeholder (`muted_foreground`, the token `walker.rs`'s
    /// placeholder paint uses) in both focus states — otherwise a user
    /// can't tell entered text from placeholder text by color alone.
    #[test]
    fn input_text_color_differs_from_placeholder_color_in_both_focus_states() {
        let theme = WgpuTheme::default();
        assert_ne!(theme.input(true).text_color, theme.tokens.muted_foreground);
        assert_ne!(theme.input(false).text_color, theme.tokens.muted_foreground);
        assert_eq!(
            theme.input(true).text_color,
            theme.tokens.surface_foreground
        );
        assert_eq!(
            theme.input(false).text_color,
            theme.tokens.surface_foreground
        );
    }

    /// #503/#532: shadcn's reference `Input` is `border: 1px` +
    /// `padding-left: 12px` (and the same on the right, via
    /// `Insets::symmetric`) in a border-box model, so the real outer-edge-
    /// to-text-start distance is `stroke_width_hairline + 12px`, not a flat
    /// 12px — #503 fixed the padding component; #532 added the missing
    /// border component.
    #[test]
    fn input_horizontal_padding_matches_shadcn_reference() {
        let theme = WgpuTheme::default();
        let expected = theme.tokens.spacing.stroke_width_hairline + 12.0;
        for active in [true, false] {
            let padding = theme.input(active).padding;
            assert_eq!(padding.left, expected, "active={active}");
            assert_eq!(padding.right, expected, "active={active}");
        }
    }

    /// #471: `input_selection_fill` must default to `primary`'s own value
    /// so splitting it off doesn't change `WgpuTheme::default()`'s
    /// (already high-contrast) dark-palette appearance.
    #[test]
    fn default_theme_input_selection_fill_matches_primary() {
        let tokens = WgpuTheme::default().tokens;
        assert_eq!(tokens.input_selection_fill, tokens.primary);
    }

    /// #471: both focus states' `selection_fill` must track
    /// `tokens.input_selection_fill`, not `tokens.primary` directly — the
    /// whole point of the split is that a theme (e.g.
    /// `examples/shadcn-parity`'s `light_theme()`) can override just the
    /// selection-highlight color without recoloring `primary`'s many
    /// other, non-selection consumers (progress/slider fill, switch "on"
    /// state, checkbox fill, segmented-control active label).
    #[test]
    fn input_selection_fill_tracks_input_selection_fill_token_not_primary() {
        let mut theme = WgpuTheme::default();
        theme.tokens.input_selection_fill = Color::rgba(0.1, 0.2, 0.3, 1.0);
        let expected = theme.tokens.input_selection_fill;
        for active in [false, true] {
            let style = theme.input(active);
            assert_eq!(style.selection_fill, expected, "active={active}");
            assert_ne!(
                style.selection_fill, theme.tokens.primary,
                "active={active}: overriding input_selection_fill alone must \
                 change the resolved selection fill even though primary is \
                 untouched"
            );
        }
    }

    /// #504: the resolved selection fill must be the theme's selection
    /// color *as-is* — no `multiply_alpha` dampening — matching shadcn's
    /// real `selection:bg-primary` (a solid block, no opacity suffix).
    /// Pre-#504 this resolved to `input_selection_fill.multiply_alpha(0.4)`,
    /// a translucent gray wash rather than a solid highlight.
    #[test]
    fn selection_fill_is_solid_not_alpha_dampened() {
        let theme = WgpuTheme::default();
        for active in [false, true] {
            let style = theme.input(active);
            assert_eq!(
                style.selection_fill, theme.tokens.input_selection_fill,
                "active={active}: selection_fill must equal input_selection_fill \
                 verbatim, not a dampened fraction of it"
            );
        }
    }

    /// #504: selected text must recolor to `primary_foreground` — shadcn's
    /// paired `selection:text-primary-foreground` recipe — not keep
    /// painting the field's plain, unchanged `text_color`.
    #[test]
    fn selected_text_color_tracks_primary_foreground() {
        let mut theme = WgpuTheme::default();
        theme.tokens.primary_foreground = Color::rgba(0.3, 0.4, 0.5, 1.0);
        for active in [false, true] {
            let style = theme.input(active);
            assert_eq!(
                style.selected_text_color, theme.tokens.primary_foreground,
                "active={active}"
            );
            assert_ne!(
                style.selected_text_color, style.text_color,
                "active={active}: selected text must recolor away from the \
                 field's plain text_color"
            );
        }
    }

    /// #433 review (rendered-pixel check, not just an alpha-value
    /// assertion — an alpha-only assertion can't catch this): running the
    /// resolver's actual idle fill through this renderer's real linear
    /// blend, over `tokens.surface` — the background the fill actually
    /// sits on in practice (#546: `examples/shadcn-parity/shadcn.html`'s
    /// `<input>` elements live in a bare page `div`, sibling to — not
    /// inside — `.parity-card`, so the real shadcn reference this renderer
    /// is matched against composites on the page background, not
    /// `card_fill`) — must land on the same final sRGB pixel shadcn's
    /// naive sRGB-space composite of the same nominal `color-mix` alpha
    /// would — not the visibly brighter pixel the pre-correction alpha
    /// produced.
    #[test]
    fn input_idle_fill_matches_shadcns_srgb_composited_look_once_rendered() {
        use crate::types::{linear_to_srgb, srgb_to_linear};
        let theme = WgpuTheme::dark();
        let idle = theme.input(false);
        let bg = theme.tokens.surface;
        let naive_css_alpha = theme.tokens.input.a * 0.30;

        // What this renderer's actual linear pipeline produces for the
        // corrected fill, re-encoded back to sRGB (what a screenshot shows).
        let fg_linear = srgb_to_linear(idle.fill.r);
        let bg_linear = srgb_to_linear(bg.r);
        let rendered_linear = fg_linear * idle.fill.a + bg_linear * (1.0 - idle.fill.a);
        let rendered_srgb = linear_to_srgb(rendered_linear);

        // What a browser would show for the literal, uncorrected shadcn
        // alpha, composited directly in sRGB (gamma) space.
        let shadcn_srgb = theme.tokens.input.r * naive_css_alpha + bg.r * (1.0 - naive_css_alpha);

        assert!(
            (rendered_srgb - shadcn_srgb).abs() < 0.01,
            "rendered pixel {rendered_srgb} should match shadcn's sRGB-\
             composited look {shadcn_srgb} within rounding, not the \
             brighter linear-blend result the naive alpha would have given"
        );
    }

    /// #546: the rest-state fill's absolute value, not just its internal
    /// consistency (the test above only checks the renderer's corrected
    /// alpha agrees with its own naive-sRGB target, whatever backdrop that
    /// target used). Pinned to the actual shadcn measurement cited in the
    /// issue — `rgb(21,21,21)`-ish — so a future backdrop swap back to
    /// `card_fill` (which lands on `rgb(33,33,33)`-ish) or any other
    /// regression toward the pre-#546 `rgb(12,12,12)`-ish look fails loudly
    /// here instead of only in a pixel-diff screenshot test.
    #[test]
    fn input_idle_fill_rendered_pixel_matches_shadcns_measured_value() {
        use crate::types::{linear_to_srgb, srgb_to_linear};
        let theme = WgpuTheme::dark();
        let idle = theme.input(false);
        let bg = theme.tokens.surface;

        let fg_linear = srgb_to_linear(idle.fill.r);
        let bg_linear = srgb_to_linear(bg.r);
        let rendered_linear = fg_linear * idle.fill.a + bg_linear * (1.0 - idle.fill.a);
        let rendered_255 = linear_to_srgb(rendered_linear) * 255.0;

        assert!(
            (rendered_255 - 21.0).abs() < 1.5,
            "rest-state input fill should render ~rgb(21,21,21), matching \
             shadcn's measured dark-theme value — got {rendered_255}"
        );
    }

    /// #546 review round 3: the test above pins the bare-*page* backdrop
    /// case (`tokens.surface`, `~21/255`) — this pins the *other* real
    /// shadcn placement, an `Input` nested in a `Card`
    /// (`examples/showcase-common`'s own `text_field_section()` gallery),
    /// against `tokens.card_fill` as the backdrop a caller with that real
    /// context hands in. Both are correct for their own placement: a
    /// translucent `dark:bg-input/30` fill composites with whatever is
    /// actually behind it, so a single hardcoded backdrop (`card_fill` in
    /// round 1, then `tokens.surface` in round 2) can only ever be right
    /// for one of the two — this and the test above together guard both.
    #[test]
    fn input_idle_fill_rendered_pixel_matches_card_fill_backdrop_when_given_one() {
        use crate::types::{linear_to_srgb, srgb_to_linear};
        let theme = WgpuTheme::dark();
        let card_bg = theme.tokens.card_fill;
        let idle =
            theme.input_for_viewport_and_blend_space(false, 1024.0, BlendSpace::Linear, card_bg);

        let fg_linear = srgb_to_linear(idle.fill.r);
        let bg_linear = srgb_to_linear(card_bg.r);
        let rendered_linear = fg_linear * idle.fill.a + bg_linear * (1.0 - idle.fill.a);
        let rendered_255 = linear_to_srgb(rendered_linear) * 255.0;

        assert!(
            (rendered_255 - 33.5).abs() < 1.5,
            "a Card-nested input's rest-state fill should render ~rgb(33,33,33) \
             against card_fill's own backdrop — got {rendered_255}"
        );
        assert_ne!(
            idle.fill,
            theme.input(false).fill,
            "a Card backdrop and the context-free default (bare page) backdrop \
             must resolve to visibly different fill alphas — the whole point of \
             threading a real backdrop through instead of hardcoding one"
        );
    }

    /// #546 review round 2: `input_resolve`'s `linear_alpha_for_srgb_blend`
    /// correction only reproduces shadcn's look on a [`BlendSpace::Linear`]
    /// target — a [`BlendSpace::SrgbDirect`] target (the common
    /// `EncodedUnorm` browser-canvas case) never linearizes, so it must get
    /// the *uncorrected* naive `color-mix` alpha instead (see
    /// `input_resolve`'s own doc comment for why). This pins the alpha
    /// itself, not just the rendered pixel (the next test), so a future
    /// change that re-applies the linear correction unconditionally fails
    /// here even if someone's rendered-pixel assertion tolerance papers
    /// over the (smaller, but still wrong) rendered-pixel drift.
    #[test]
    fn input_idle_fill_alpha_skips_the_linear_correction_under_srgb_direct_blend_space() {
        let theme = WgpuTheme::dark();
        let bg = theme.tokens.surface;
        let linear =
            theme.input_for_viewport_and_blend_space(false, 1024.0, BlendSpace::Linear, bg);
        let srgb_direct =
            theme.input_for_viewport_and_blend_space(false, 1024.0, BlendSpace::SrgbDirect, bg);

        let naive_css_alpha = theme.tokens.input.a * 0.30 * theme.tokens.input_idle_fill_opacity;
        assert!(
            (srgb_direct.fill.a - naive_css_alpha).abs() < 1e-5,
            "SrgbDirect's idle fill alpha should be the uncorrected naive \
             css alpha {naive_css_alpha}, got {}",
            srgb_direct.fill.a
        );
        assert!(
            srgb_direct.fill.a > linear.fill.a,
            "SrgbDirect's alpha ({}) must be the larger, uncorrected value — \
             Linear's own correction shrinks the alpha to counteract a \
             linear-light blend that never happens under SrgbDirect ({})",
            srgb_direct.fill.a,
            linear.fill.a
        );
    }

    /// #546 review round 2 (rendered-pixel check, mirroring
    /// `input_idle_fill_rendered_pixel_matches_shadcns_measured_value`'s
    /// `Linear` version, but for the `BlendSpace::SrgbDirect`/`EncodedUnorm`
    /// browser-canvas pipeline): that pipeline's `fs_ui_triangles_encode_srgb`
    /// shader writes already sRGB-encoded values straight into a plain
    /// UNORM target, which the GPU's fixed-function blend unit then
    /// composites *directly* — no linear decode/re-encode round-trip, so
    /// the real rendered pixel is the plain sRGB-space blend, not
    /// `input_idle_fill_matches_shadcns_srgb_composited_look_once_rendered`'s
    /// linear one. Applying the `Linear`-space correction's (too small)
    /// alpha through this direct blend is exactly the round-2 regression a
    /// fresh review caught: it re-collapses the rendered pixel back down
    /// near the pre-#546 `rgb(12,12,12)`-ish look instead of shadcn's
    /// `rgb(21,21,21)`-ish rest-state fill.
    #[test]
    fn input_idle_fill_rendered_pixel_matches_shadcns_measured_value_under_srgb_direct_blend_space()
    {
        let theme = WgpuTheme::dark();
        let bg = theme.tokens.surface;
        let idle =
            theme.input_for_viewport_and_blend_space(false, 1024.0, BlendSpace::SrgbDirect, bg);

        // No linearization — `BlendSpace::SrgbDirect`'s own direct sRGB
        // blend, matching `components::button::blend_channel`'s
        // `SrgbDirect` arm.
        let rendered_255 = (idle.fill.r * idle.fill.a + bg.r * (1.0 - idle.fill.a)) * 255.0;

        assert!(
            (rendered_255 - 21.0).abs() < 1.5,
            "rest-state input fill should render ~rgb(21,21,21) on an \
             EncodedUnorm/SrgbDirect target too, matching shadcn's measured \
             dark-theme value — got {rendered_255}"
        );
    }

    /// #540: shadcn's real `Input` recipe never conditions its
    /// `dark:bg-input/30` background on `focus-visible` — only the
    /// border/ring do (`input_focus_stroke`). A prior `input_active_fill` token brightened the fill on
    /// focus (`rgb(44,44,44)`-ish vs. the idle `rgb(12,12,12)`-ish look)
    /// where shadcn's own fill stays flat regardless of focus. Checked
    /// against both `default()` and `alt_theme()` (distinct `input`/
    /// `card_fill`/`input_idle_fill_opacity` values) so the invariant
    /// holds for any token set, not just the one it was originally
    /// observed on.
    #[test]
    fn input_fill_is_focus_invariant() {
        for theme in [WgpuTheme::default(), alt_theme()] {
            assert_eq!(
                theme.input(true).fill,
                theme.input(false).fill,
                "focused and idle fill must be identical — shadcn's Input \
                 background doesn't change on focus"
            );
        }
    }

    /// #433: the idle stroke must be the full-strength `--input` token
    /// (shadcn's `border-input`, at its own native alpha), not `border`
    /// dampened further by an extra `.with_alpha(0.22)` multiplier — the
    /// pre-#433 input read as a near-invisible hairline.
    #[test]
    fn input_idle_stroke_is_full_strength_input_token() {
        let theme = WgpuTheme::dark();
        let backdrop = theme.tokens.surface;
        // `SrgbDirect` (the web canvas) paints the CSS token as it is.
        assert_eq!(
            theme
                .input_and_blend_space(false, BlendSpace::SrgbDirect, backdrop)
                .stroke,
            theme.tokens.input
        );
        // #1240: a `Linear` target keeps the token's colour and solves only
        // the alpha, against the tinted fill the border sits over.
        let linear = theme.input(false).stroke;
        assert_eq!(
            (linear.r, linear.g, linear.b),
            (
                theme.tokens.input.r,
                theme.tokens.input.g,
                theme.tokens.input.b
            )
        );
        assert!(linear.a < theme.tokens.input.a, "{linear:?}");
        assert_ne!(
            theme.tokens.input, theme.tokens.border,
            "`--input` and `--border` are distinct shadcn tokens (15% vs 10% \
             alpha in the pinned dark palette) — the fixture must actually \
             exercise that distinction"
        );
    }

    /// #433: `Input`'s font size/line-height must be its own resolution,
    /// distinct from the generic `body_style()` (previously a flat,
    /// unrelated 13px) — and identical regardless of focus, since the box
    /// must not resize when a field gains or loses focus.
    #[test]
    fn input_text_style_differs_from_body_style_and_is_focus_invariant() {
        let theme = WgpuTheme::default();
        let idle_text_style = theme.input(false).text_style;
        assert_eq!(idle_text_style, theme.input(true).text_style);
        assert_ne!(
            idle_text_style.font_size_px,
            theme.body_style().font_size_px
        );
        assert_eq!(idle_text_style.font_size_px, 14.0);
        assert_eq!(idle_text_style.line_height_px, 20.0);
    }

    /// #433 review follow-up: a flat 1px vertical padding left most of the
    /// fixed `input_height` box above the text — `text_field_editable`'s
    /// caret/selection quads are drawn at exactly `text_rect.size.height`,
    /// so an off-center inset paints an oversized caret too. Padding must
    /// vertically center one line of `text_style` in the box, for both
    /// focus states.
    #[test]
    fn input_padding_centers_one_line_in_the_fixed_height_box() {
        let theme = WgpuTheme::default();
        for active in [false, true] {
            let style = theme.input(active);
            let text_rect_height =
                theme.tokens.spacing.input_height - style.padding.top - style.padding.bottom;
            assert!(
                (text_rect_height - style.text_style.line_height_px).abs() < 0.01,
                "active={active}: padding-inset height {text_rect_height} must equal \
                 one line ({}), got top={} bottom={}",
                style.text_style.line_height_px,
                style.padding.top,
                style.padding.bottom
            );
            assert_eq!(
                style.padding.top, style.padding.bottom,
                "active={active}: vertical padding must be symmetric to center the line"
            );
        }
    }

    /// #437: at/above the `md:` breakpoint, `input_for_viewport` must
    /// resolve to exactly the same (desktop) [`InputStyle`] as the
    /// pre-#437 [`WgpuTheme::input`] — no behavior change for the ~15
    /// existing call sites that keep calling `input` directly.
    #[test]
    fn input_for_viewport_matches_input_at_and_above_the_md_breakpoint() {
        let theme = WgpuTheme::default();
        for active in [false, true] {
            assert_eq!(
                theme.input_for_viewport(active, 768.0),
                theme.input(active),
                "active={active}: exactly at the breakpoint must take the desktop branch"
            );
            assert_eq!(
                theme.input_for_viewport(active, 1024.0),
                theme.input(active),
                "active={active}: comfortably above the breakpoint must match too"
            );
        }
    }

    /// #437: below the `md:` breakpoint, `input_for_viewport` must switch
    /// to shadcn's `text-base` branch (16px/24px) instead of `input`'s
    /// always-desktop `md:text-sm` (14px/20px) — the load-bearing behavior
    /// this issue adds. `padding` must re-center on the new line height too,
    /// not just the font size.
    #[test]
    fn input_for_viewport_resolves_text_base_below_the_md_breakpoint() {
        let theme = WgpuTheme::default();
        for active in [false, true] {
            let narrow = theme.input_for_viewport(active, 767.99);
            assert_eq!(narrow.text_style.font_size_px, 16.0, "active={active}");
            assert_eq!(narrow.text_style.line_height_px, 24.0, "active={active}");
            assert_ne!(
                narrow.text_style.font_size_px,
                theme.input(active).text_style.font_size_px,
                "active={active}: must differ from the desktop-only `input` resolution"
            );
            let text_rect_height =
                theme.tokens.spacing.input_height - narrow.padding.top - narrow.padding.bottom;
            assert!(
                (text_rect_height - narrow.text_style.line_height_px).abs() < 0.01,
                "active={active}: narrow padding must still center the (taller) line"
            );
        }
    }

    /// #437: `input_for_viewport`'s viewport-width axis changes only
    /// `text_style`/`padding` — every color/geometry field it shares with
    /// `input` (fill, stroke, corner radius, …) must stay byte-for-byte
    /// identical regardless of width, for both focus states.
    #[test]
    fn input_for_viewport_leaves_every_non_text_field_unchanged() {
        let theme = WgpuTheme::default();
        for active in [false, true] {
            let desktop = theme.input(active);
            let narrow = theme.input_for_viewport(active, 320.0);
            assert_eq!(narrow.fill, desktop.fill, "active={active}");
            assert_eq!(narrow.stroke, desktop.stroke, "active={active}");
            assert_eq!(narrow.stroke_width, desktop.stroke_width, "active={active}");
            assert_eq!(
                narrow.corner_radius, desktop.corner_radius,
                "active={active}"
            );
            assert_eq!(narrow.text_color, desktop.text_color, "active={active}");
            assert_eq!(
                narrow.selection_fill, desktop.selection_fill,
                "active={active}"
            );
            assert_eq!(narrow.caret_color, desktop.caret_color, "active={active}");
        }
    }

    /// #437: `input_invalid_for_viewport` must track `input_for_viewport`'s
    /// own font-size switch exactly (an invalid field's text doesn't get a
    /// different breakpoint than a valid one), while keeping the
    /// destructive-stroke treatment [`WgpuTheme::input_invalid`] applies.
    #[test]
    fn input_invalid_for_viewport_tracks_the_same_breakpoint_with_a_destructive_stroke() {
        let theme = WgpuTheme::default();
        for active in [false, true] {
            let narrow = theme.input_invalid_for_viewport(active, 320.0);
            assert_eq!(
                narrow.text_style,
                theme.input_for_viewport(active, 320.0).text_style,
                "active={active}"
            );
            assert_eq!(narrow.stroke, theme.tokens.destructive, "active={active}");
        }
    }
}
