//! Project the painted hit regions that cover native browser links.
//! Work in screen coordinates until the link's final CSS inverse transform.
use mikui_graphics::{CornerRadii, HitTestEntry, Point, Rect};

pub(super) type Polygon = Vec<Point>;

pub(super) fn rectangle(bounds: Rect) -> Polygon {
    vec![
        bounds.origin,
        Point::new(bounds.width_end(), bounds.origin.y),
        Point::new(bounds.width_end(), bounds.height_end()),
        Point::new(bounds.origin.x, bounds.height_end()),
    ]
}

// Follow the radius clamp in Graphics hit testing. Approximate each quarter
// circle to within 1/16 logical pixel in the element's local coordinates.
fn rounded(rect: Rect, radii: CornerRadii) -> Polygon {
    use std::f32::consts::FRAC_PI_2;
    let limit = rect.size.width.min(rect.size.height).max(0.) * 0.5;
    let mut points = Vec::new();
    for (index, (corner, radius)) in rectangle(rect)
        .into_iter()
        .zip([
            radii.top_left,
            radii.top_right,
            radii.bottom_right,
            radii.bottom_left,
        ])
        .enumerate()
    {
        let r = radius.clamp(0., limit);
        if r == 0. {
            points.push(corner);
            continue;
        }
        let x = corner.x + if index == 0 || index == 3 { r } else { -r };
        let y = corner.y + if index < 2 { r } else { -r };
        let steps = (FRAC_PI_2 * (2. * r).sqrt()).ceil().max(1.) as usize;
        for step in 0..=steps {
            let angle = (index as f32 + 2. + step as f32 / steps as f32) * FRAC_PI_2;
            let (sin, cos) = angle.sin_cos();
            points.push(Point::new(x + r * cos, y + r * sin));
        }
    }
    points
}

// Partition a convex polygon by the successive edges of a clockwise cover.
// Each outside piece is final. Only the part inside every edge is covered.
fn partition(mut inside: Polygon, cover: &[Point], mut outside: impl FnMut(Polygon)) -> Polygon {
    let Some(mut a) = cover.last().copied() else {
        return Vec::new();
    };
    for &b in cover {
        let Some(mut p) = inside.last().copied() else {
            break;
        };
        let side = |q: Point| (b.x - a.x) * (q.y - a.y) - (b.y - a.y) * (q.x - a.x);
        let mut keep = Vec::new();
        let mut cut = Vec::new();
        for q in inside {
            let (from, to) = (side(p), side(q));
            if (from < 0.) != (to < 0.) {
                let fraction = from / (from - to);
                let crossing =
                    Point::new(p.x + (q.x - p.x) * fraction, p.y + (q.y - p.y) * fraction);
                keep.push(crossing);
                cut.push(crossing);
            }
            if to < 0. {
                cut.push(q);
            } else {
                keep.push(q);
            }
            p = q;
        }
        if cut.len() >= 3 {
            outside(cut);
        }
        inside = keep;
        a = b;
    }
    inside
}

pub(super) fn silhouette(hit: &HitTestEntry, bounds: Rect) -> Polygon {
    let mut shape = rounded(hit.rect, hit.corner_radii);
    if let Some(matrix) = hit.transform {
        for p in &mut shape {
            *p = matrix.apply(*p);
        }
        if matrix.a * matrix.d < matrix.b * matrix.c {
            shape.reverse();
        }
    }
    shape = partition(shape, &rectangle(bounds), |_| {});
    if let Some(chain) = &hit.rounded_clip {
        for &(rect, radii) in chain.iter() {
            shape = partition(shape, &rounded(rect, radii), |_| {});
        }
    }
    shape
}

pub(super) fn uncovered(visible: Rect, covers: &[Polygon]) -> Vec<Polygon> {
    let mut pieces = vec![rectangle(visible)];
    for cover in covers.iter().filter(|shape| shape.len() >= 3) {
        let mut next = Vec::new();
        for piece in pieces {
            partition(piece, cover, |part| next.push(part));
        }
        pieces = next;
    }
    pieces
}

#[cfg(test)]
mod tests {
    use super::*;
    use mikui_graphics::{types::Affine2, Size};
    use mikui_runtime::AppTree;
    fn rect(x: f32, y: f32, w: f32, h: f32) -> Rect {
        Rect::new(Point::new(x, y), Size::new(w, h))
    }
    fn contains(pieces: &[Polygon], x: f32, y: f32) -> bool {
        pieces.iter().any(|poly| {
            poly.iter()
                .zip(poly.iter().cycle().skip(1))
                .all(|(a, b)| (b.x - a.x) * (y - a.y) >= (b.y - a.y) * (x - a.x))
        })
    }

    #[wasm_bindgen_test::wasm_bindgen_test]
    fn native_hit_area_excludes_overlapping_covers_once() {
        let link = rect(10., 10., 32., 32.);
        let covers = [
            rectangle(rect(0., 0., 100., 22.)),
            rectangle(rect(20., 15., 10., 40.)),
        ];
        let parts = uncovered(link, &covers);
        assert!(contains(&parts, 12., 24.));
        assert!(contains(&parts, 32., 24.));
        assert!(!contains(&parts, 22., 18.));
        assert!(!contains(&parts, 22., 24.));
        assert!(uncovered(link, &[rectangle(link)]).is_empty());
    }

    #[wasm_bindgen_test::wasm_bindgen_test]
    fn raised_transformed_control_leaves_former_position_and_rounded_corner_clickable() {
        let link = rect(0., 0., 160., 80.);
        let hit = HitTestEntry {
            node: AppTree::new().root(),
            rect: rect(50., 10., 20., 20.),
            corner_radii: CornerRadii::all(6.),
            action: None,
            disabled: false,
            clip_rect: None,
            rounded_clip: None,
            value_rect: None,
            transform: Some(Affine2::around_pivot(Point::new(0., 0.), 0., 2.)),
        };
        let parts = uncovered(link, &[silhouette(&hit, link)]);
        assert!(contains(&parts, 60., 20.));
        assert!(contains(&parts, 101., 21.));
        assert!(!contains(&parts, 105., 25.));
        assert!(!contains(&parts, 120., 40.));
    }
}
