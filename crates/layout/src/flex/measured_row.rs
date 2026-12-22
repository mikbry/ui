use crate::geometry::{Point, Rect};

pub(super) struct Item {
    pub rect: Rect,
    pub gap_before: f32,
    /// An empty item with a share of the free width, attached to its successor.
    pub spacer: Option<u16>,
}

/// Place measured items in centered horizontal lines. Optional spacers
/// follow their successor onto a new line and divide that line's free width.
/// Returns the total content height, including inter-line gaps.
pub(super) fn layout(items: &mut [Item], width: f32, wrap: bool, line_gap: f32) -> f32 {
    let mut lines = Vec::new();
    let (mut current, mut basis, mut line_height) = (Vec::new(), 0.0, 0.0_f32);
    let mut content_end = None;
    for (index, item) in items.iter_mut().enumerate() {
        if wrap {
            item.rect.size.width = item.rect.size.width.min(width);
        }
        let size = item.rect.size;
        if wrap && item.spacer.is_none() && basis + item.gap_before + size.width > width {
            if let Some(split) = content_end.take() {
                let pending = current.split_off(split);
                lines.push((std::mem::replace(&mut current, pending), basis, line_height));
                (basis, line_height) = (0.0, 0.0);
            }
        }
        let gap = if content_end.is_none() {
            0.0
        } else {
            item.gap_before
        };
        basis += gap + size.width;
        line_height = line_height.max(size.height);
        current.push((index, gap));
        if item.spacer.is_none() {
            content_end = Some(current.len());
        }
    }
    if !current.is_empty() {
        lines.push((current, basis, line_height));
    }

    let mut y = 0.0;
    let line_count = lines.len();
    for (members, basis, line_height) in lines {
        let shares = members
            .iter()
            .filter_map(|&(i, _)| items[i].spacer)
            .map(f32::from)
            .sum::<f32>();
        let space_per_share = (width - basis).max(0.0) / shares.max(1.0);
        let mut x = 0.0;
        for (i, gap) in members {
            x += gap;
            let item = &mut items[i];
            if let Some(share) = item.spacer {
                item.rect.size.width = f32::from(share) * space_per_share;
            }
            item.rect.origin = Point::new(x, y + (line_height - item.rect.size.height) / 2.0);
            x += item.rect.size.width;
        }
        y += line_height + line_gap;
    }
    if line_count == 0 {
        0.0
    } else {
        y - line_gap
    }
}
