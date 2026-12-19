//! Image cards and responsive grid layout for an embedded collection or HUD.

use mikui_runtime::ImageFit;

use crate::theme::{CardStyle, TextVariant, WgpuTheme};
use crate::types::{
    Axis, ImageSource, Insets, Point, Rect, Scene, Size, StackCursor, StackStyle, TextAlign,
};

use super::{card, image, label};

/// Content of an embedded collection card. The host supplies the label in
/// either state and can change the state between frames.
#[derive(Debug, Clone, PartialEq)]
pub struct CollectionCard<'a> {
    pub label: &'a str,
    pub state: CollectionCardState<'a>,
}

#[derive(Debug, Clone, PartialEq)]
pub enum CollectionCardState<'a> {
    Found {
        source: ImageSource,
        natural_size: Size,
        fit: ImageFit,
    },
    /// A themed placeholder with a host-supplied status label.
    Locked { placeholder: &'a str },
}

/// Grid dimensions in logical pixels.
#[derive(Debug, Clone, Copy, PartialEq)]
pub struct CollectionGridLayout {
    /// Target minimum width before the grid wraps. A single column can
    /// shrink below this width to fit its container.
    pub min_card_width: f32,
    /// Spacing between columns and between rows.
    pub gap: f32,
}

impl Default for CollectionGridLayout {
    fn default() -> Self {
        Self {
            min_card_width: 128.0,
            gap: 12.0,
        }
    }
}

/// Paint a collection card with the existing card chrome and a label beneath
/// its media. A locked card emits a themed placeholder surface and status text.
pub fn collection_card(
    scene: &mut Scene,
    rect: Rect,
    entry: &CollectionCard<'_>,
    theme: &WgpuTheme,
) {
    if rect.size.width <= 0.0 || rect.size.height <= 0.0 {
        return;
    }
    let mut chrome = theme.card();
    // #1240: no blend space in scope; the native default, solved against this
    // card's own fill over the theme `surface`.
    chrome.stroke = crate::theme::stroke_for_blend_space(
        chrome.stroke,
        chrome.fill,
        theme.tokens.surface,
        super::BlendSpace::Linear,
    );
    card(scene, rect, chrome);

    let padding = (theme.tokens.spacing.padding_panel * 0.5)
        .max(chrome.stroke_width)
        .min(rect.size.width.min(rect.size.height) * 0.125);
    let content = rect.inset(Insets::all(padding));
    let label_variant = match &entry.state {
        CollectionCardState::Found { .. } => TextVariant::Body,
        CollectionCardState::Locked { .. } => TextVariant::Muted,
    };
    let label_style = theme.text_style(label_variant);
    let label_height = label_style.line_height_px.min(content.size.height * 0.4);
    let mut stack = StackCursor::new(
        content,
        StackStyle {
            axis: Axis::Vertical,
            gap: padding,
            padding: Insets::all(0.0),
        },
    );
    let media = stack.next(Size::new(
        content.size.width,
        content.size.height - label_height - padding,
    ));
    let caption = stack.next(Size::new(content.size.width, label_height));
    let image_style = theme.image();
    match &entry.state {
        CollectionCardState::Found {
            source,
            natural_size,
            fit,
        } => image(
            scene,
            media,
            *natural_size,
            *fit,
            source.clone(),
            image_style,
        ),
        CollectionCardState::Locked { placeholder } => {
            card(
                scene,
                media,
                CardStyle {
                    fill: theme.tokens.surface_sunken,
                    corner_radius: image_style.corner_radius,
                    ..chrome
                },
            );
            let mut status_style = label_style;
            status_style.align = TextAlign::Center;
            let height = label_style.line_height_px.min(media.size.height);
            let status = Rect::new(
                Point::new(media.origin.x, media.center().y - height * 0.5),
                Size::new(media.size.width, height),
            );
            scene.push_clip(status);
            label(scene, status, *placeholder, status_style);
            scene.pop_clip();
        }
    }
    scene.push_clip(caption);
    label(scene, caption, entry.label, label_style);
    scene.pop_clip();
}

/// Paint cards in row-major order and return their bounds in input order.
///
/// Columns share the available width and cards have square outer bounds.
/// A partial last row keeps the same column widths. The bounds can also be
/// used for hit testing or computing the scroll extent. Empty collections
/// and non-positive or non-finite widths produce no cards.
pub fn collection_grid(
    scene: &mut Scene,
    origin: Point,
    available_width: f32,
    entries: &[CollectionCard<'_>],
    layout: CollectionGridLayout,
    theme: &WgpuTheme,
) -> Vec<Rect> {
    if entries.is_empty() || !available_width.is_finite() || available_width <= 0.0 {
        return Vec::new();
    }
    // Use f64 for the fit calculation so summing two logical widths is safe.
    let width = f64::from(available_width);
    let min_width = f64::from(layout.min_card_width.max(1.0));
    let gap = f64::from(layout.gap.clamp(0.0, available_width).max(0.0));
    let columns = (((width + gap) / (min_width + gap)).floor() as usize).clamp(1, entries.len());
    let card_width = (width - gap * (columns - 1) as f64) / columns as f64;
    let step = card_width + gap;
    let size = Size::new(card_width as f32, card_width as f32);

    entries
        .iter()
        .enumerate()
        .map(|(index, entry)| {
            let x = origin.x + ((index % columns) as f64 * step) as f32;
            let y = origin.y + ((index / columns) as f64 * step) as f32;
            let rect = Rect::new(Point::new(x, y), size);
            collection_card(scene, rect, entry, theme);
            rect
        })
        .collect()
}

#[cfg(test)]
mod tests;
