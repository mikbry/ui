//! Paint an anchored dropdown level and return the geometry used for input.
use mikui_runtime::IconDocument;

use crate::{theme::WgpuTheme, Color, CornerRadii, Point, Quad, Rect, Scene, Size};

use super::{label, panel, MenuRow};

/// Visual props for one menu row, independent of the host's input state.
pub struct DropdownPanelRow<'a> {
    pub row: MenuRow<'a>,
    pub icon: Option<&'a IconDocument>,
    pub separator_before: bool,
    pub destructive: bool,
    pub submenu: bool,
    pub radio: bool,
    pub context: Option<&'a mikui_core::components::context_menu::ContextEntry>,
}

const PADDING: f32 = 4.0;
const ROW_HEIGHT: f32 = 28.0;
const SEPARATOR_HEIGHT: f32 = 9.0;

pub fn dropdown_panel_size(width: f32, rows: &[DropdownPanelRow<'_>]) -> Size {
    let separators = rows
        .iter()
        .filter(|row| {
            row.separator_before || row.context.is_some_and(|entry| entry.separator_before)
        })
        .count();
    Size::new(
        width,
        rows.len() as f32 * ROW_HEIGHT + separators as f32 * SEPARATOR_HEIGHT + PADDING * 2.0,
    )
}

/// Draw with the same panel and text primitives as other Graphics menus.
/// Each returned rectangle belongs to one selectable row. Separators and
/// blank panel padding are deliberately outside the row rectangles.
pub fn dropdown_panel(
    scene: &mut Scene,
    rect: Rect,
    rows: &[DropdownPanelRow<'_>],
    theme: &WgpuTheme,
    rtl: bool,
) -> Vec<Rect> {
    let mut style = theme.panel_compact();
    style.padding = crate::types::Insets::all(PADDING);
    style.corner_radius = theme.tokens.spacing.radius_card;
    let content = panel(scene, rect, style);
    let mut y = content.origin.y;
    let widget = |x, y, w, h| Rect::new(Point::new(x, y), Size::new(w, h));
    let paint_box = |scene: &mut Scene, rect, color, radius| {
        scene.quad(Quad {
            rect,
            fill: color,
            corner_radii: CornerRadii::all(radius),
            stroke: None,
        });
    };
    let mut bounds = Vec::with_capacity(rows.len());
    for options in rows {
        let row = &options.row;
        let entry = options.context;
        let heading = entry.is_some_and(|entry| entry.is_heading());
        if options.separator_before || entry.is_some_and(|entry| entry.separator_before) {
            paint_box(
                scene,
                widget(content.origin.x, y + 4.0, content.size.width, 1.0),
                theme.tokens.border,
                0.0,
            );
            y += SEPARATOR_HEIGHT;
        }
        let highlighted = row.highlighted && !row.disabled;
        let row_rect = widget(content.origin.x, y, content.size.width, ROW_HEIGHT);
        bounds.push(row_rect);
        if highlighted {
            paint_box(scene, row_rect, theme.tokens.accent, 4.0);
        }
        let ink = if heading {
            theme.tokens.muted_foreground
        } else if row.disabled {
            theme.tokens.muted_foreground.with_alpha(0.5)
        } else if options.destructive || entry.is_some_and(|entry| entry.destructive) {
            theme.tokens.destructive
        } else if highlighted {
            theme.tokens.accent_foreground
        } else {
            theme.tokens.surface_foreground
        };
        let mut start = 6.0;
        let mut end = 6.0;
        let inline = |inset: f32, width: f32, from_end: bool| {
            if rtl != from_end {
                row_rect.width_end() - inset - width
            } else {
                row_rect.origin.x + inset
            }
        };
        if let Some(icon) = options
            .icon
            .or_else(|| entry.and_then(|entry| entry.icon.as_ref()))
        {
            crate::walker::icon::render_document(
                icon,
                scene,
                widget(inline(start, 16.0, false), y + 6.0, 16.0, 16.0),
                ink,
            );
            start += 22.0;
        }
        let checkable = options.radio || entry.is_some_and(|entry| entry.is_checkable());
        let mark_center = Point::new(inline(13.0, 0.0, true), row_rect.center().y);
        if checkable && (row.committed || entry.is_some_and(|entry| entry.checked())) {
            paint_mark(
                scene,
                mark_center,
                &[(-5.0, 0.0), (-1.5, 3.5), (5.0, -3.0)],
                ink,
            );
        }
        if options.submenu {
            let direction = if rtl { -1.0 } else { 1.0 };
            paint_mark(
                scene,
                mark_center,
                &[
                    (-2.0 * direction, -4.0),
                    (2.0 * direction, 0.0),
                    (-2.0 * direction, 4.0),
                ],
                ink,
            );
        }
        if checkable || options.submenu {
            end += 18.0;
        }
        if let Some(shortcut) = entry.and_then(|entry| entry.shortcut.as_deref()) {
            let width = 8.0 * shortcut.chars().count() as f32;
            label(
                scene,
                widget(inline(end, width, true), y + 5.0, width, 18.0),
                shortcut,
                crate::TextStyle {
                    color: theme.tokens.muted_foreground,
                    font_size_px: 12.0,
                    line_height_px: 18.0,
                    align: if rtl {
                        crate::types::TextAlign::Start
                    } else {
                        crate::types::TextAlign::End
                    },
                    ..theme.body_style()
                },
            );
            end += width + 6.0;
        }
        let width = (row_rect.size.width - start - end).max(0.0);
        label(
            scene,
            widget(inline(start, width, false), y + 4.0, width, 20.0),
            row.label,
            crate::TextStyle {
                color: ink,
                font_size_px: if heading { 12.0 } else { 14.0 },
                line_height_px: 20.0,
                align: if rtl {
                    crate::types::TextAlign::End
                } else {
                    crate::types::TextAlign::Start
                },
                ..theme.body_style()
            },
        );
        y += ROW_HEIGHT;
    }
    bounds
}

fn paint_mark(scene: &mut Scene, center: Point, points: &[(f32, f32)], color: Color) {
    const STROKE: f32 = 1.5;
    for segment in points.windows(2) {
        let (x0, y0) = segment[0];
        let (x1, y1) = segment[1];
        let dx = x1 - x0;
        let dy = y1 - y0;
        let length = dx.hypot(dy) + STROKE;
        let pivot = Point::new(center.x + (x0 + x1) / 2.0, center.y + (y0 + y1) / 2.0);
        scene.push_transform(crate::types::NodeTransform {
            pivot,
            rotation: dy.atan2(dx),
            scale: 1.0,
            opacity: 1.0,
        });
        scene.quad(Quad {
            rect: Rect::new(
                Point::new(pivot.x - length / 2.0, pivot.y - STROKE / 2.0),
                Size::new(length, STROKE),
            ),
            fill: color,
            corner_radii: CornerRadii::all(STROKE / 2.0),
            stroke: None,
        });
        scene.pop_transform();
    }
}
