//! Render-neutral presentation values carried by ordinary elements.

/// A theme token or a palette value with a light and dark form.
#[derive(Clone, Copy, Debug, PartialEq)]
pub enum Paint {
    /// Resolve shared recipe tokens against the active theme at paint time.
    Themed {
        light: crate::recipe::Color,
        dark: crate::recipe::Color,
    },
    Primary,
    /// Relative OKLCH color retaining the primary token's hue and opacity.
    PrimaryTone {
        light: f32,
        dark: f32,
        chroma_scale: f32,
    },
    PrimaryForeground,
    Secondary,
    SecondaryForeground,
    Background,
    Foreground,
    MutedForeground,
    Muted,
    MutedTint(f32),
    InputTint(f32),
    Border,
    Destructive,
    ForegroundTint(f32),
    BackgroundTint {
        light: f32,
        dark: f32,
    },
    DestructiveTint {
        light: f32,
        dark: f32,
    },
    Srgb {
        light: [u8; 3],
        dark: [u8; 3],
    },
}

#[derive(Clone, Copy, Debug, PartialEq)]
pub struct Surface {
    pub fill: Paint,
    pub radius: f32,
    pub stroke: Option<(Paint, f32)>,
}

/// The radius of all four corners of a box.
#[derive(Clone, Copy, Debug, PartialEq)]
pub enum Radius {
    /// In logical pixels.
    Px(f32),
    /// Fully round, whatever the size of the box.
    Full,
}

/// The radius of each corner of a box.
#[derive(Clone, Copy, Debug, PartialEq)]
pub struct Corners {
    pub top_left: Radius,
    pub top_right: Radius,
    pub bottom_right: Radius,
    pub bottom_left: Radius,
}

/// A radius that follows the theme's: `factor` times its radius, and no more
/// than `max` logical pixels.
#[derive(Clone, Copy, Debug, PartialEq)]
pub struct ScaledRadius {
    pub factor: f32,
    pub max: Option<f32>,
}

/// A value a part either sets or takes from what surrounds it.
#[derive(Clone, Copy, Debug, PartialEq)]
pub enum Inheritable<T> {
    Inherited,
    Own(T),
}

/// A length on each side of a box, in logical pixels. As insets, a negative
/// length reaches outside the box it is measured from.
#[derive(Clone, Copy, Debug, PartialEq)]
pub struct Edges {
    pub top: f32,
    pub right: f32,
    pub bottom: f32,
    pub left: f32,
}

/// As [`Edges`], where a side can be left to layout.
#[derive(Clone, Copy, Debug, PartialEq)]
pub struct PartialEdges {
    pub top: Option<f32>,
    pub right: Option<f32>,
    pub bottom: Option<f32>,
    pub left: Option<f32>,
}

/// A share of a box's own size along one axis, and logical pixels added to it.
#[derive(Clone, Copy, Debug, PartialEq)]
pub struct Offset {
    pub fraction: f32,
    pub px: f32,
}

/// How far a box is painted from where it was laid out, as CSS `translate`.
#[derive(Clone, Copy, Debug, PartialEq)]
pub struct Translation {
    pub x: Offset,
    pub y: Offset,
}

/// One layer of CSS `box-shadow`. A ring is a layer with a spread and no
/// offset or blur.
#[derive(Clone, Copy, Debug, PartialEq)]
pub struct Shadow {
    pub x: f32,
    pub y: f32,
    /// The CSS blur radius, not a standard deviation.
    pub blur: f32,
    pub spread: f32,
    pub inset: bool,
    pub color: Paint,
}

/// Inherited text color on an ordinary element.
#[derive(Clone, Copy, Debug, PartialEq)]
pub struct Foreground(pub Paint);

/// Alternate text color inherited by an element's contents on hover.
#[derive(Clone, Copy, Debug, PartialEq)]
pub struct HoverForeground(pub Paint);

/// The offset or the thickness of a text decoration.
#[derive(Clone, Copy, Debug, PartialEq)]
pub enum DecorationLength {
    /// CSS `auto`: each renderer follows the browser's choice.
    Auto,
    /// A fixed length in logical pixels.
    Px(f32),
}

/// An underline, as CSS `text-underline-offset` and
/// `text-decoration-thickness` describe it. On a Text element it is always
/// shown; [`HoverUnderline`] shows it under the pointer only.
#[derive(Clone, Copy, Debug, PartialEq)]
pub struct Underline {
    /// From the text baseline down to the top of the line.
    pub offset: DecorationLength,
    pub thickness: DecorationLength,
}

impl Underline {
    pub const AUTO: Self = Self {
        offset: DecorationLength::Auto,
        thickness: DecorationLength::Auto,
    };

    /// A fixed offset with the automatic thickness.
    pub const fn offset(px: f32) -> Self {
        Self {
            offset: DecorationLength::Px(px),
            thickness: DecorationLength::Auto,
        }
    }

    /// The offset and thickness in logical pixels, for a renderer that draws
    /// the line itself.
    ///
    /// The text system exposes no underline metrics of a font, so `auto` is
    /// what Chrome drew for the reference's font (Lato) at 10 to 48 px: a
    /// thickness of a tenth of the font size rounded down, and a distance
    /// below the baseline of a twentieth of it rounded up, each at least 1.
    pub fn resolve(self, font_size: f32) -> (f32, f32) {
        let offset = match self.offset {
            DecorationLength::Auto => (font_size / 20.).ceil().max(1.),
            DecorationLength::Px(px) => px,
        };
        let thickness = match self.thickness {
            DecorationLength::Auto => (font_size / 10.).floor().max(1.),
            DecorationLength::Px(px) => px,
        };
        (offset, thickness)
    }
}

/// An underline on the element's text while the pointer is over the element.
/// A disabled element shows none. Web applies it to any element; Graphics
/// draws it under Text elements and disclosure triggers.
#[derive(Clone, Copy, Debug, PartialEq)]
pub struct HoverUnderline(pub Underline);

/// An animated highlight across the glyphs of a text element.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct Shimmer;

impl Shimmer {
    pub const DURATION_SECONDS: f32 = 2.0;
    pub const MIN_ALPHA: f32 = 0.2;
    pub const SPREAD_PX: f32 = 40.;
    pub const SPREAD_CH: f32 = 3.;
}

/// Alternate surface fill when the pointer is over the element or inside it,
/// as CSS `:hover` matches. A disabled element shows none.
#[derive(Clone, Copy, Debug, PartialEq)]
pub struct HoverFill(pub Paint);

impl HoverFill {
    /// A control that is never filled, at rest or under the pointer.
    pub const NONE: Self = Self(Paint::Themed {
        light: crate::recipe::Color::Transparent,
        dark: crate::recipe::Color::Transparent,
    });
}

/// A ring around the element while the pointer is over it: CSS
/// `box-shadow: 0 0 0 width color`. It does not change the layout bounds.
#[derive(Clone, Copy, Debug, PartialEq)]
pub struct HoverRing(pub Outline);

/// The appearance of an element's built-in action buttons, for a control that
/// a renderer draws as one unit: the glyph colour at rest and under the
/// pointer, the fill under the pointer, and the opacity at rest (1 under the
/// pointer).
#[derive(Clone, Copy, Debug, PartialEq)]
pub struct ActionHover {
    pub foreground: Paint,
    pub hover_foreground: Paint,
    pub hover_fill: Paint,
    pub rest_opacity: f32,
}

/// Alternate fill for the trigger of an expanded surface.
#[derive(Clone, Copy, Debug, PartialEq)]
pub struct ExpandedFill(pub Paint);

/// Prefer the inline edge with less overflow. Limit height to the space
/// above or below the anchor so the popup cannot cover its own control.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct FitAroundAnchor;

/// Override a floating element's preferred width at a wider breakpoint.
#[derive(Clone, Copy, Debug, PartialEq)]
pub struct AnchorWidth {
    pub min_viewport: f32,
    pub width: f32,
}

/// Measure the panel's height at its resolved width before constraining the viewport.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct AnchorIntrinsicHeight;

/// Align a popup along its cross axis (logical inline for a vertical placement,
/// downward for a horizontal placement).
#[derive(Clone, Copy, Debug, PartialEq)]
pub struct AnchorAlignmentOffset(pub f32);

/// Size a popup from its trigger or its contents within the available width and configured cap.
#[derive(Clone, Copy, Debug, PartialEq)]
pub struct AnchorIntrinsicWidth {
    pub min: f32,
    pub match_trigger: bool,
}

/// Independent inline edges on a joined surface, in logical order.
#[derive(Clone, Copy, Debug, Default, PartialEq)]
pub struct InlineRadii {
    pub start: f32,
    pub end: f32,
}

/// An outer ring that does not change the layout bounds.
#[derive(Clone, Copy, Debug, PartialEq)]
pub struct Outline {
    pub color: Paint,
    pub width: f32,
}

/// A corner radius override that keeps the element's existing fill and stroke.
#[derive(Clone, Copy, Debug, PartialEq)]
pub struct CornerRadius(pub f32);

#[derive(Clone, Debug, PartialEq)]
pub struct TextRun {
    pub text: String,
    pub color: Paint,
}

#[derive(Clone, Debug, PartialEq)]
pub struct TextRow {
    pub runs: Vec<TextRun>,
    pub gutter: Vec<TextRun>,
    pub fill: Option<Paint>,
    pub label: Option<usize>,
}

/// Presentation for a Text element with fixed cells and optional overflow.
#[derive(Clone, Debug, PartialEq)]
pub struct PreformattedText {
    pub rows: Vec<TextRow>,
    pub row_part: Option<&'static str>,
    pub font_size: f32,
    pub line_height: f32,
    pub cell: f32,
    pub padding: f32,
    pub padding_top: f32,
    pub padding_bottom: f32,
    pub gutter: f32,
    pub wrap: bool,
    pub max_height: Option<f32>,
    pub vertical_scroll: bool,
}

/// What a modal overlay does to the page behind it: CSS
/// `background-color: rgb(0 0 0 / alpha)` with `backdrop-filter: blur(blur)`.
#[derive(Clone, Copy, Debug, PartialEq)]
pub struct Scrim {
    /// Alpha of the black, as CSS states it (composited on sRGB values).
    pub alpha: f32,
    /// The CSS `blur()` length: the Gaussian's standard deviation, in
    /// logical px.
    pub blur: f32,
}

impl Scrim {
    /// The page stays as it is.
    pub const NONE: Self = Self {
        alpha: 0.,
        blur: 0.,
    };
    /// A modal dialog: `bg-black/10 backdrop-blur-xs`.
    pub const MODAL: Self = Self {
        alpha: 0.10,
        blur: 4.,
    };
    /// A floating panel, such as a drawer: `bg-black/30 backdrop-blur-sm`.
    pub const FLOATING_PANEL: Self = Self {
        alpha: 0.30,
        blur: 8.,
    };
}

#[derive(Clone, Copy, Debug, PartialEq)]
pub struct PanelRecipe {
    pub inset: f32,
    pub breakpoint: f32,
    pub side_breakpoint: f32,
    pub side_width: f32,
    pub narrow_side_fraction: f32,
    pub max_vertical_gap: f32,
    pub height: f32,
    pub center_width: f32,
    pub center_margin: f32,
    pub scrim: Scrim,
    pub radius: f32,
    pub stack_offset: f32,
}

/// What a painter draws around a modal panel on an edge or in the middle. A
/// panel carrying it is as high as its content where its edge leaves the
/// height free.
#[derive(Clone, Copy, Debug, PartialEq)]
pub struct PanelFrame {
    /// The panel's border on an edge: the panel colour, and the border colour
    /// in a dark theme. It takes space.
    pub border: f32,
    pub shadows: [crate::ShadowLayer; 2],
    /// A centered panel has a ring in the foreground colour, not a border.
    pub ring_width: f32,
    pub ring_alpha: f32,
    pub dark_ring_alpha: f32,
}

/// Exterior decoration for a floating surface, outside its content clip.
#[derive(Clone, Copy, Debug, PartialEq)]
pub struct Elevation {
    pub ring_width: f32,
    pub ring_alpha: f32,
    pub shadows: [crate::ShadowLayer; 2],
}

/// An inset, decorative dashed stroke. Does not change layout.
#[derive(Clone, Copy, Debug, PartialEq)]
pub struct DashedBorder {
    pub color: Paint,
    pub width: f32,
    pub radius: f32,
}

/// An intrinsic inline size for surfaces without measurable content.
#[derive(Clone, Copy, Debug, PartialEq)]
pub struct IntrinsicWidth(pub u32);

/// Base width used by the default stylesheet when no explicit width is
/// resolved, including before a responsive utility becomes active.
#[derive(Clone, Copy, Debug, PartialEq)]
pub struct FallbackWidth(pub u32);

/// Preferred paragraph rhythm and wrapping on hosts with a text layout engine.
#[derive(Clone, Copy, Debug, PartialEq)]
pub struct Paragraph {
    pub line_height_em: f32,
    pub balance: bool,
}

/// Balanced lines on hosts with a text layout engine, CSS `text-wrap:
/// balance`, while the viewport is narrower than `below_px`; `None` balances at
/// any width. From that width the text wraps greedily. The Web renderer leaves
/// one with a width to its stylesheet.
#[derive(Clone, Copy, Debug, PartialEq)]
pub struct BalancedText {
    pub below_px: Option<f32>,
}

impl BalancedText {
    /// Lines beyond which a browser stops balancing a text.
    pub const MAX_LINES: usize = 6;

    pub const ALWAYS: Self = Self { below_px: None };
    /// Balance below the 768px breakpoint, `text-pretty` from there.
    pub const BELOW_MD: Self = Self {
        below_px: Some(768.0),
    };

    pub fn applies(self, viewport_width: f32) -> bool {
        self.below_px.is_none_or(|width| viewport_width < width)
    }
}

/// Maximum visible lines of plain, wrapping text. Keep the full accessible string.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct LineClamp(pub std::num::NonZeroU16);

/// Intrinsic leaf sizing from the widest of its possible labels.
#[derive(Clone, Debug, PartialEq)]
pub struct LabelBox {
    pub labels: Vec<String>,
    pub font_size: f32,
    pub line_height: f32,
    pub inline_inset: f32,
    pub height: f32,
}

/// The least width of a choice field's list, for one whose trigger is only
/// as wide as its chosen label.
#[derive(Clone, Copy, Debug, PartialEq)]
pub struct ListMinWidth(pub f32);

/// Paint this element above the other elements in its current layer.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct Raised(pub bool);

/// A transient paint effect, applied after measuring the element. The
/// origin is a fraction of the element's box on each axis.
#[derive(Debug, Clone, Copy, PartialEq)]
pub struct PaintMotion {
    pub x: f32,
    pub y: f32,
    pub scale: f32,
    pub opacity: f32,
    pub blur: f32,
    pub origin: [f32; 2],
}

impl Default for PaintMotion {
    fn default() -> Self {
        Self {
            x: 0.,
            y: 0.,
            scale: 1.,
            opacity: 1.,
            blur: 0.,
            origin: [0.5; 2],
        }
    }
}

/// Appearance and popup metrics for a single-line choice field.
#[derive(Clone, Copy, Debug, PartialEq)]
pub struct ChoiceField {
    pub row_height: f32,
    pub height: f32,
    pub radius: f32,
    pub padding_start: f32,
    pub padding_end: f32,
    pub border_width: f32,
    pub border: Paint,
    /// A transparent trigger in light mode. Dark mode tints the input.
    pub dark_fill: Paint,
    pub dark_hover_fill: Paint,
    pub text: Paint,
    pub font_size: f32,
    pub line_height: f32,
    pub icon: Paint,
    pub icon_size: f32,
    pub icon_inset: f32,
    pub group_indent: f32,
    pub focus_ring_width: f32,
    pub focus_ring_opacity: f32,
    pub invalid_ring: Option<Outline>,
    pub disabled_opacity: f32,
}

/// Reflect an icon's artwork in an RTL direction scope without changing its layout.
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
pub struct MirrorInRtl;

/// The side of a sized Button's icon, over the one its size names.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct ButtonIconSize(pub u32);

/// Shared logical pixel inset and gap for a stack of related sections.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct SectionSpacing(pub u32);

/// Which edges use the inherited section spacing.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum SectionInset {
    Inline,
    All,
}

/// Which of a card's top and bottom padding follows the section spacing.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct SectionBlockInset {
    pub top: bool,
    pub bottom: bool,
}

/// The fill of a ghost button under the pointer:
/// `hover:bg-muted dark:hover:bg-muted/50`.
pub const GHOST_HOVER_FILL: Paint = Paint::Themed {
    light: crate::recipe::Color::Token(crate::recipe::Token::Muted),
    dark: crate::recipe::Color::Tint(crate::recipe::Token::Muted, 0.5),
};

#[cfg(test)]
mod underline_tests {
    use super::*;

    /// The values Chrome computes for the reference's triggers, and what it
    /// drew for `auto`.
    #[test]
    fn hover_underlines_carry_the_reference_values() {
        assert_eq!(
            crate::accordion::accordion(false).hover_underline,
            HoverUnderline(Underline::AUTO)
        );
        assert_eq!(
            crate::collapsible::PREVIEW_HOVER_UNDERLINE,
            HoverUnderline(Underline::offset(4.))
        );
        assert_eq!(crate::button::LINK_UNDERLINE, Underline::offset(4.));
        for (size, offset, thickness) in [
            (10., 1., 1.),
            (14., 1., 1.),
            (20., 1., 2.),
            (24., 2., 2.),
            (30., 2., 3.),
            (48., 3., 4.),
        ] {
            assert_eq!(Underline::AUTO.resolve(size), (offset, thickness), "{size}");
        }
        assert_eq!(Underline::offset(4.).resolve(14.), (4., 1.));
    }
}
