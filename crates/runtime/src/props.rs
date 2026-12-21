//! Variant enums shared by every binding.
//!
//! `ButtonVariant` and `TextVariant` belong to the runtime layer because every
//! binding needs to set them on a node and every renderer needs to read them.
//! `mikui-core::headless` re-exports these names so existing consumers keep
//! the `mikui_core::headless::ButtonVariant` path (no public-API churn).

use serde::{Deserialize, Serialize};

/// Visual flavour of a button node.
#[derive(Clone, Copy, Debug, Eq, Hash, PartialEq, Serialize, Deserialize)]
#[non_exhaustive]
#[serde(rename_all = "snake_case")]
pub enum ButtonVariant {
    Primary,
    Secondary,
    Destructive,
    Outline,
    Ghost,
    Link,
}

impl ButtonVariant {
    /// Stable integer code used by C / Python FFI to identify a variant.
    /// Order is **load-bearing** — the C header exposes the same numbers as
    /// `MIKUI_BUTTON_PRIMARY` … `MIKUI_BUTTON_LINK`. Do not reorder.
    pub fn from_ffi(code: i32) -> Result<Self, ButtonVariantParseError> {
        match code {
            0 => Ok(Self::Primary),
            1 => Ok(Self::Secondary),
            2 => Ok(Self::Destructive),
            3 => Ok(Self::Outline),
            4 => Ok(Self::Ghost),
            5 => Ok(Self::Link),
            other => Err(ButtonVariantParseError(other)),
        }
    }

    pub fn to_ffi(self) -> i32 {
        match self {
            Self::Primary => 0,
            Self::Secondary => 1,
            Self::Destructive => 2,
            Self::Outline => 3,
            Self::Ghost => 4,
            Self::Link => 5,
        }
    }
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct ButtonVariantParseError(pub i32);

impl std::fmt::Display for ButtonVariantParseError {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        write!(f, "unknown button variant code: {}", self.0)
    }
}

impl std::error::Error for ButtonVariantParseError {}

/// Physical size of a Button with explicit sizing. Text sizes fit their
/// content, while icon sizes reserve a square.
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "kebab-case")]
#[non_exhaustive]
pub enum ButtonSize {
    /// Text-sized control for links and triggers in running text.
    Inline,
    Xs,
    Sm,
    #[default]
    Default,
    Lg,
    IconXs,
    IconSm,
    Icon,
    IconLg,
}

impl ButtonSize {
    /// Default metrics for an explicitly sized control, in logical pixels.
    pub fn metrics(self) -> ButtonMetrics {
        let (height, font_size, icon, gap, padding, icon_padding, square) = match self {
            Self::Inline => (20, 14.0, 14, 4, 0, 0, false),
            Self::Xs => (24, 12.0, 12, 4, 8, 6, false),
            Self::Sm => (28, 12.8, 14, 4, 10, 6, false),
            Self::Default => (32, 14.0, 16, 6, 10, 8, false),
            Self::Lg => (36, 14.0, 16, 6, 10, 8, false),
            Self::IconXs => (24, 12.0, 12, 0, 0, 0, true),
            Self::IconSm => (28, 14.0, 16, 0, 0, 0, true),
            Self::Icon => (32, 14.0, 16, 0, 0, 0, true),
            Self::IconLg => (36, 14.0, 16, 0, 0, 0, true),
        };
        ButtonMetrics {
            height,
            font_size,
            icon,
            gap,
            padding,
            icon_padding,
            square,
        }
    }

    pub fn as_str(self) -> &'static str {
        match self {
            Self::Inline => "inline",
            Self::Xs => "xs",
            Self::Sm => "sm",
            Self::Default => "default",
            Self::Lg => "lg",
            Self::IconXs => "icon-xs",
            Self::IconSm => "icon-sm",
            Self::Icon => "icon",
            Self::IconLg => "icon-lg",
        }
    }
}

/// The intrinsic dimensions of a sized button.
#[derive(Clone, Copy, Debug)]
pub struct ButtonMetrics {
    pub height: u32,
    pub font_size: f32,
    pub icon: u32,
    pub gap: u32,
    pub padding: u32,
    pub icon_padding: u32,
    pub square: bool,
}

/// Where a button adornment appears in inline flow.
#[derive(Clone, Copy, Debug, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "kebab-case")]
pub enum ButtonIconPosition {
    Start,
    End,
}

/// Optional appearance and content of a button. Keeping this optional lets
/// plain buttons continue to use an application's existing theme metrics.
#[derive(Clone, Debug, Default, PartialEq, Eq, Serialize, Deserialize)]
pub struct ButtonDetails {
    pub size: Option<ButtonSize>,
    pub rounded: bool,
    pub accessible_name: Option<String>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub end_text: Option<String>,
    pub leading_icon: Option<crate::IconDocument>,
    pub trailing_icon: Option<crate::IconDocument>,
    pub loading: Option<ButtonIconPosition>,
    pub href: Option<String>,
    #[serde(default, skip_serializing_if = "std::ops::Not::not")]
    pub link_new_tab: bool,
}

impl ButtonDetails {
    /// Selects the sized recipe. Adornments use the default size when the
    /// caller does not specify one.
    pub fn uses_sized_recipe(&self) -> bool {
        self.size.is_some() || self.has_start() || self.has_end()
    }

    pub fn has_start(&self) -> bool {
        self.leading_icon.is_some() || self.loading == Some(ButtonIconPosition::Start)
    }

    pub fn has_end(&self) -> bool {
        self.trailing_icon.is_some() || self.loading == Some(ButtonIconPosition::End)
    }
}

/// Opaque sRGB background and text colors for a Badge.
#[derive(Clone, Copy, Debug, Eq, PartialEq, Serialize, Deserialize)]
pub struct BadgeColors {
    pub background: [u8; 3],
    pub foreground: [u8; 3],
}

/// Custom Badge colors for light and dark themes.
#[derive(Clone, Copy, Debug, Eq, PartialEq, Serialize, Deserialize)]
pub struct BadgePalette {
    pub light: BadgeColors,
    pub dark: BadgeColors,
}

impl BadgePalette {
    /// Tailwind sRGB palette equivalents (50/700 in light, 950/300 in dark).
    pub const BLUE: Self = Self::new(
        [239, 246, 255],
        [20, 71, 230],
        [22, 36, 86],
        [142, 197, 255],
    );
    pub const GREEN: Self = Self::new([240, 253, 244], [0, 130, 54], [3, 46, 21], [123, 241, 168]);
    pub const SKY: Self = Self::new([240, 249, 255], [0, 105, 168], [5, 47, 74], [116, 212, 255]);
    pub const PURPLE: Self = Self::new(
        [250, 245, 255],
        [130, 0, 219],
        [60, 3, 102],
        [218, 178, 255],
    );
    pub const RED: Self = Self::new([254, 242, 242], [193, 0, 7], [70, 8, 9], [255, 162, 162]);

    pub const fn new(
        light_background: [u8; 3],
        light_foreground: [u8; 3],
        dark_background: [u8; 3],
        dark_foreground: [u8; 3],
    ) -> Self {
        Self {
            light: BadgeColors {
                background: light_background,
                foreground: light_foreground,
            },
            dark: BadgeColors {
                background: dark_background,
                foreground: dark_foreground,
            },
        }
    }
}

/// Opaque sRGB colors for an inline Alert.
#[derive(Clone, Copy, Debug, Eq, PartialEq, Serialize, Deserialize)]
pub struct AlertColors {
    pub background: [u8; 3],
    pub foreground: [u8; 3],
    pub border: [u8; 3],
}

/// Light and dark colors for a custom Alert tone.
#[derive(Clone, Copy, Debug, Eq, PartialEq, Serialize, Deserialize)]
pub struct AlertPalette {
    pub light: AlertColors,
    pub dark: AlertColors,
}

impl AlertPalette {
    /// Decode the palette stored on an Alert node.
    pub fn from_wire(value: &serde_json::Value) -> Option<Self> {
        Self::deserialize(value).ok()
    }

    /// An amber tone for warnings that need attention without implying an error.
    pub const WARNING: Self = Self {
        light: AlertColors {
            background: [255, 251, 235],
            foreground: [120, 53, 15],
            border: [253, 230, 138],
        },
        dark: AlertColors {
            background: [69, 26, 3],
            foreground: [255, 251, 235],
            border: [120, 53, 15],
        },
    };
}

/// Semantic role of a text node.
#[derive(Clone, Copy, Debug, Eq, Hash, PartialEq, Serialize, Deserialize)]
#[non_exhaustive]
#[serde(rename_all = "snake_case")]
pub enum TextVariant {
    Body,
    Heading1,
    Heading2,
    Heading3,
    Caption,
    Label,
    Code,
    Heading4,
}

impl TextVariant {
    /// Document outline level, independent of the chosen text size.
    pub fn heading_level(self) -> Option<u8> {
        match self {
            Self::Heading1 => Some(1),
            Self::Heading2 => Some(2),
            Self::Heading3 => Some(3),
            Self::Heading4 => Some(4),
            _ => None,
        }
    }

    /// Stable integer code used by C / Python FFI to identify a variant.
    pub fn from_ffi(code: i32) -> Result<Self, TextVariantParseError> {
        match code {
            0 => Ok(Self::Body),
            1 => Ok(Self::Heading1),
            2 => Ok(Self::Heading2),
            3 => Ok(Self::Heading3),
            4 => Ok(Self::Caption),
            5 => Ok(Self::Label),
            6 => Ok(Self::Code),
            7 => Ok(Self::Heading4),
            other => Err(TextVariantParseError(other)),
        }
    }

    pub fn to_ffi(self) -> i32 {
        match self {
            Self::Body => 0,
            Self::Heading1 => 1,
            Self::Heading2 => 2,
            Self::Heading3 => 3,
            Self::Caption => 4,
            Self::Label => 5,
            Self::Code => 6,
            Self::Heading4 => 7,
        }
    }
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct TextVariantParseError(pub i32);

impl std::fmt::Display for TextVariantParseError {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        write!(f, "unknown text variant code: {}", self.0)
    }
}

impl std::error::Error for TextVariantParseError {}

/// How an `Image` node's content is scaled to fit its laid-out box when the
/// box's aspect ratio does not match the image's own (#196). Mirrors CSS
/// `object-fit: contain` / `object-fit: cover` — `fill`/`none` are not
/// offered, keeping the choice binary and unambiguous for every backend.
#[derive(Clone, Copy, Debug, Eq, Hash, PartialEq, Serialize, Deserialize)]
#[non_exhaustive]
#[serde(rename_all = "snake_case")]
pub enum ImageFit {
    /// Scale down (preserving aspect ratio) until the whole image fits
    /// inside the box, letterboxing the remainder transparent.
    Contain,
    /// Scale up (preserving aspect ratio) until the box is fully covered,
    /// cropping whatever overflows.
    Cover,
}

impl ImageFit {
    /// Stable integer code used by C / Python FFI to identify a fit mode.
    /// Order is **load-bearing** — the C header exposes the same numbers as
    /// `MIKUI_IMAGE_FIT_CONTAIN` / `MIKUI_IMAGE_FIT_COVER`. Do not reorder.
    pub fn from_ffi(code: i32) -> Result<Self, ImageFitParseError> {
        match code {
            0 => Ok(Self::Contain),
            1 => Ok(Self::Cover),
            other => Err(ImageFitParseError(other)),
        }
    }

    pub fn to_ffi(self) -> i32 {
        match self {
            Self::Contain => 0,
            Self::Cover => 1,
        }
    }
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct ImageFitParseError(pub i32);

impl std::fmt::Display for ImageFitParseError {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        write!(f, "unknown image fit code: {}", self.0)
    }
}

impl std::error::Error for ImageFitParseError {}

/// Which part of a `Table` a `TableSection` node represents (#274) — mirrors
/// shadcn/ui's `TableHeader`/`TableBody`/`TableFooter` split (`<thead>`/
/// `<tbody>`/`<tfoot>`), each carrying different default chrome (a header's
/// bottom border, a footer's muted fill) that a flat list of rows with no
/// section tag couldn't express per-backend.
#[derive(Clone, Copy, Debug, Eq, Hash, PartialEq, Serialize, Deserialize)]
#[non_exhaustive]
#[serde(rename_all = "snake_case")]
pub enum TableSectionKind {
    Header,
    Body,
    Footer,
}

impl TableSectionKind {
    /// Stable integer code used by C / Python FFI to identify a section.
    /// Order is **load-bearing** — do not reorder.
    pub fn from_ffi(code: i32) -> Result<Self, TableSectionKindParseError> {
        match code {
            0 => Ok(Self::Header),
            1 => Ok(Self::Body),
            2 => Ok(Self::Footer),
            other => Err(TableSectionKindParseError(other)),
        }
    }

    pub fn to_ffi(self) -> i32 {
        match self {
            Self::Header => 0,
            Self::Body => 1,
            Self::Footer => 2,
        }
    }
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct TableSectionKindParseError(pub i32);

impl std::fmt::Display for TableSectionKindParseError {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        write!(f, "unknown table section kind code: {}", self.0)
    }
}

impl std::error::Error for TableSectionKindParseError {}

/// What a `TableCell` node represents (#274; review round 2 replaced the
/// original plain `header: bool`) — mirrors HTML/ARIA's three-way split a
/// single bool can't: a plain data cell (`<td>`, `role="cell"`), a column
/// header (`<th scope="col">`, `role="columnheader"` — shadcn's
/// `TableHead`), and a row header (`<th scope="row">`,
/// `role="rowheader"`) — the leading, bolded label cell a body row can
/// still want (e.g. "Total" in a footer row, or a row's own identifying
/// name), documented on [`crate::tree::TableCellProps`] since #274 shipped
/// but never actually representable: the original `bool` could only ever
/// produce a column header, silently mislabeling every row-header use case
/// as a column header instead.
#[derive(Clone, Copy, Debug, Default, Eq, Hash, PartialEq, Serialize, Deserialize)]
#[non_exhaustive]
#[serde(rename_all = "snake_case")]
pub enum TableCellKind {
    #[default]
    Data,
    ColumnHeader,
    RowHeader,
}

impl TableCellKind {
    /// Stable integer code used by C / Python FFI to identify a cell kind.
    /// Order is **load-bearing** — do not reorder.
    pub fn from_ffi(code: i32) -> Result<Self, TableCellKindParseError> {
        match code {
            0 => Ok(Self::Data),
            1 => Ok(Self::ColumnHeader),
            2 => Ok(Self::RowHeader),
            other => Err(TableCellKindParseError(other)),
        }
    }

    pub fn to_ffi(self) -> i32 {
        match self {
            Self::Data => 0,
            Self::ColumnHeader => 1,
            Self::RowHeader => 2,
        }
    }

    /// `true` for either header kind — the old `header: bool`'s own
    /// question, kept as a convenience for a caller that only cares
    /// "is this a `<th>` at all", not which scope.
    pub fn is_header(self) -> bool {
        !matches!(self, Self::Data)
    }
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct TableCellKindParseError(pub i32);

impl std::fmt::Display for TableCellKindParseError {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        write!(f, "unknown table cell kind code: {}", self.0)
    }
}

impl std::error::Error for TableCellKindParseError {}

/// Encoding of an `Image` node's [`crate::tree::ImageSource::Encoded`]
/// bytes (#196). Scoped to the two formats issue #196 asks for; a decoder
/// routes on this tag instead of re-sniffing magic bytes at every
/// consumption site.
#[derive(Clone, Copy, Debug, Eq, Hash, PartialEq, Serialize, Deserialize)]
#[non_exhaustive]
#[serde(rename_all = "snake_case")]
pub enum ImageFormat {
    Png,
    WebP,
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn button_variant_ffi_roundtrip() {
        for variant in [
            ButtonVariant::Primary,
            ButtonVariant::Secondary,
            ButtonVariant::Destructive,
            ButtonVariant::Outline,
            ButtonVariant::Ghost,
            ButtonVariant::Link,
        ] {
            let code = variant.to_ffi();
            assert_eq!(ButtonVariant::from_ffi(code).unwrap(), variant);
        }
    }

    #[test]
    fn button_variant_ffi_rejects_unknown_code() {
        assert!(ButtonVariant::from_ffi(99).is_err());
        assert!(ButtonVariant::from_ffi(-1).is_err());
    }

    #[test]
    fn table_section_kind_ffi_roundtrip() {
        for kind in [
            TableSectionKind::Header,
            TableSectionKind::Body,
            TableSectionKind::Footer,
        ] {
            let code = kind.to_ffi();
            assert_eq!(TableSectionKind::from_ffi(code).unwrap(), kind);
        }
    }

    #[test]
    fn table_section_kind_ffi_rejects_unknown_code() {
        assert!(TableSectionKind::from_ffi(99).is_err());
        assert!(TableSectionKind::from_ffi(-1).is_err());
    }

    #[test]
    fn table_cell_kind_ffi_roundtrip() {
        for kind in [
            TableCellKind::Data,
            TableCellKind::ColumnHeader,
            TableCellKind::RowHeader,
        ] {
            let code = kind.to_ffi();
            assert_eq!(TableCellKind::from_ffi(code).unwrap(), kind);
        }
    }

    #[test]
    fn table_cell_kind_ffi_rejects_unknown_code() {
        assert!(TableCellKind::from_ffi(99).is_err());
        assert!(TableCellKind::from_ffi(-1).is_err());
    }

    #[test]
    fn table_cell_kind_is_header_is_true_for_either_header_kind_only() {
        assert!(!TableCellKind::Data.is_header());
        assert!(TableCellKind::ColumnHeader.is_header());
        assert!(TableCellKind::RowHeader.is_header());
    }

    #[test]
    fn text_variant_ffi_roundtrip() {
        for variant in [
            TextVariant::Body,
            TextVariant::Heading1,
            TextVariant::Heading2,
            TextVariant::Heading3,
            TextVariant::Caption,
            TextVariant::Label,
            TextVariant::Code,
            TextVariant::Heading4,
        ] {
            let code = variant.to_ffi();
            assert_eq!(TextVariant::from_ffi(code).unwrap(), variant);
        }
    }

    #[test]
    fn image_fit_ffi_roundtrip() {
        for fit in [ImageFit::Contain, ImageFit::Cover] {
            let code = fit.to_ffi();
            assert_eq!(ImageFit::from_ffi(code).unwrap(), fit);
        }
    }

    #[test]
    fn image_fit_ffi_rejects_unknown_code() {
        assert!(ImageFit::from_ffi(99).is_err());
        assert!(ImageFit::from_ffi(-1).is_err());
    }
}
