//! Render-neutral presentation values carried by ordinary elements.

/// A theme token or a palette value with a light and dark form.
#[derive(Clone, Copy, Debug, PartialEq)]
pub enum Paint {
    Foreground,
    MutedForeground,
    Muted,
    Destructive,
    ForegroundTint(f32),
    DestructiveTint { light: f32, dark: f32 },
    Srgb { light: [u8; 3], dark: [u8; 3] },
}

#[derive(Clone, Copy, Debug, PartialEq)]
pub struct Surface {
    pub fill: Paint,
    pub radius: f32,
}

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
