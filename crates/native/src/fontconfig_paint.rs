//! COLR version 1, the colour glyphs of some emoji fonts. HarfBuzz walks a
//! glyph's paint graph; what it says is kept as a list of steps, and the steps
//! are drawn here. FreeType only fills the glyph outlines that clip them.
//!
//! Coordinates are those of HarfBuzz at 1000 per em, y up.

use std::ffi::{c_int, c_uint, c_void};

use crate::fontconfig_ffi::{HbColorLine, HbColorStop, HbFont, Paint, PaintFuncs};

/// The most steps of one glyph; an emoji has some hundreds.
const MAX_STEPS: usize = 8192;
/// The widest or highest picture, in pixels.
const MAX_SIDE: f32 = 2048.0;
/// The most groups or clips inside one another.
const MAX_DEPTH: usize = 16;

/// `[xx, yx, xy, yy, dx, dy]`: x' = xx x + xy y + dx, y' = yx x + yy y + dy.
pub(crate) type Affine = [f32; 6];

/// `inner`, then `outer`.
fn then(outer: Affine, inner: Affine) -> Affine {
    let [a, b, c, d, e, f] = outer;
    let [g, h, i, j, k, l] = inner;
    [
        a * g + c * h,
        b * g + d * h,
        a * i + c * j,
        b * i + d * j,
        a * k + c * l + e,
        b * k + d * l + f,
    ]
}

fn apply([a, b, c, d, e, f]: Affine, x: f32, y: f32) -> (f32, f32) {
    (a * x + c * y + e, b * x + d * y + f)
}

fn invert([a, b, c, d, e, f]: Affine) -> Option<Affine> {
    let det = a * d - b * c;
    (det.is_finite() && det.abs() > 1e-12).then_some([
        d / det,
        -b / det,
        -c / det,
        a / det,
        (c * f - d * e) / det,
        (b * e - a * f) / det,
    ])
}

/// Colours along a gradient.
#[derive(Debug, Clone, Default)]
pub(crate) struct Line {
    /// Offset and straight RGBA.
    pub(crate) stops: Vec<(f32, [f32; 4])>,
    /// 0 pads, 1 repeats, 2 reflects.
    pub(crate) extend: c_int,
}

impl Line {
    /// The premultiplied colour at `t`. The stops are sorted.
    fn at(&self, t: f32) -> [f32; 4] {
        let (Some(&(first, _)), Some(&(last, _))) = (self.stops.first(), self.stops.last()) else {
            return [0.0; 4];
        };
        let length = last - first;
        let t = match self.extend {
            1 if length > 0.0 => first + (t - first).rem_euclid(length),
            2 if length > 0.0 => {
                let u = (t - first).rem_euclid(2.0 * length);
                first + if u > length { 2.0 * length - u } else { u }
            }
            _ => t,
        };
        let after = self.stops.partition_point(|&(offset, _)| offset <= t);
        if after == 0 {
            return premultiply(self.stops[0].1);
        }
        let (from, low) = self.stops[after - 1];
        let Some(&(to, high)) = self.stops.get(after) else {
            return premultiply(low);
        };
        let part = (t - from) / (to - from);
        let (low, high) = (premultiply(low), premultiply(high));
        std::array::from_fn(|i| low[i] + (high[i] - low[i]) * part)
    }
}

#[derive(Debug, Clone)]
pub(crate) enum Fill {
    /// Straight RGBA.
    Solid([f32; 4]),
    /// Three points: the line from the first to the second, and where the
    /// third turns the lines of one colour.
    Linear([f32; 6], Line),
    /// Two circles: `x0, y0, r0, x1, y1, r1`.
    Radial([f32; 6], Line),
    /// Center, then the start and end angle in radians, counterclockwise.
    Sweep([f32; 4], Line),
}

impl Fill {
    fn at(&self, x: f32, y: f32) -> [f32; 4] {
        match self {
            Self::Solid(color) => premultiply(*color),
            &Self::Linear([x0, y0, x1, y1, x2, y2], ref line) => {
                // The gradient goes at right angles to the third point's line.
                let (nx, ny) = (y2 - y0, x0 - x2);
                let norm = nx * nx + ny * ny;
                let (mut dx, mut dy) = (x1 - x0, y1 - y0);
                if norm > 0.0 {
                    let along = (dx * nx + dy * ny) / norm;
                    (dx, dy) = (nx * along, ny * along);
                }
                let length = dx * dx + dy * dy;
                if length > 0.0 {
                    line.at(((x - x0) * dx + (y - y0) * dy) / length)
                } else {
                    [0.0; 4]
                }
            }
            &Self::Radial([x0, y0, r0, x1, y1, r1], ref line) => {
                // The largest t whose circle passes through the point and has
                // a radius.
                let (cx, cy, cr) = (x1 - x0, y1 - y0, r1 - r0);
                let (px, py) = (x - x0, y - y0);
                let a = cx * cx + cy * cy - cr * cr;
                let b = -2.0 * (px * cx + py * cy + r0 * cr);
                let c = px * px + py * py - r0 * r0;
                let roots = if a.abs() < 1e-6 {
                    [(b != 0.0).then_some(-c / b), None]
                } else {
                    let root = (b * b - 4.0 * a * c).sqrt();
                    [(-b + root) / (2.0 * a), (-b - root) / (2.0 * a)].map(Some)
                };
                roots
                    .into_iter()
                    .flatten()
                    .filter(|t| t.is_finite() && r0 + t * cr >= 0.0)
                    .reduce(f32::max)
                    .map_or([0.0; 4], |t| line.at(t))
            }
            &Self::Sweep([cx, cy, start, end], ref line) => {
                let angle = (y - cy).atan2(x - cx).rem_euclid(std::f32::consts::TAU);
                if end == start {
                    line.at(f32::from(angle >= start))
                } else {
                    line.at((angle - start) / (end - start))
                }
            }
        }
    }
}

#[derive(Debug, Clone)]
pub(crate) enum Step {
    PushTransform(Affine),
    PopTransform,
    ClipGlyph(u32),
    /// `xmin, ymin, xmax, ymax`.
    ClipRectangle([f32; 4]),
    PopClip,
    Fill(Fill),
    PushGroup,
    /// HarfBuzz's composite mode.
    PopGroup(c_int),
}

/// A rectangle of pixels: `left` and `top` from the pen, y up.
#[derive(Debug, Clone, Copy, PartialEq)]
pub(crate) struct Frame {
    pub(crate) left: i32,
    pub(crate) top: i32,
    pub(crate) width: usize,
    pub(crate) height: usize,
}

/// The glyph outlines of the face.
pub(crate) trait Outlines {
    /// The box of a glyph's outline, `xmin, ymin, xmax, ymax`.
    fn bounds(&mut self, glyph: u32) -> Option<[f32; 4]>;
    /// How much of each pixel of `frame` the outline covers, moved by
    /// `transform` to pixels from the pen; rows from the top.
    fn cover(&mut self, glyph: u32, transform: Affine, frame: Frame) -> Option<Vec<u8>>;
}

/// The corners of a box, moved.
fn corners(transform: Affine, [x0, y0, x1, y1]: [f32; 4]) -> [(f32, f32); 4] {
    [(x0, y0), (x1, y0), (x1, y1), (x0, y1)].map(|(x, y)| apply(transform, x, y))
}

/// The rectangle that holds every clip: nothing is painted outside them.
fn frame(steps: &[Step], base: Affine, outlines: &mut impl Outlines) -> Option<Frame> {
    let mut transforms = vec![base];
    let mut found: Option<[f32; 4]> = None;
    for step in steps {
        let current = *transforms.last()?;
        let clip = match *step {
            Step::PushTransform(transform) => {
                transforms.push(then(current, transform));
                None
            }
            Step::PopTransform => {
                transforms.pop();
                None
            }
            Step::ClipGlyph(glyph) => outlines.bounds(glyph),
            Step::ClipRectangle(rectangle) => Some(rectangle),
            _ => None,
        };
        let Some(clip) = clip.filter(|c| c[2] > c[0] && c[3] > c[1]) else {
            continue;
        };
        for (x, y) in corners(current, clip) {
            let all = found.get_or_insert([x, y, x, y]);
            *all = [all[0].min(x), all[1].min(y), all[2].max(x), all[3].max(y)];
        }
    }
    let [x0, y0, x1, y1] = found?;
    let (left, bottom) = (x0.floor(), y0.floor());
    let (width, height) = (x1.ceil() - left, y1.ceil() - bottom);
    let sound = width >= 1.0 && height >= 1.0 && width <= MAX_SIDE && height <= MAX_SIDE;
    (sound && left.abs() < MAX_SIDE && bottom.abs() < MAX_SIDE).then_some(Frame {
        left: left as i32,
        top: (bottom + height) as i32,
        width: width as usize,
        height: height as usize,
    })
}

fn premultiply([r, g, b, a]: [f32; 4]) -> [f32; 4] {
    let a = a.clamp(0.0, 1.0);
    [r * a, g * a, b * a, a]
}

/// `source` put on `backdrop` with one of HarfBuzz's composite modes, both
/// premultiplied.
fn composite(mode: c_int, source: [f32; 4], backdrop: [f32; 4]) -> [f32; 4] {
    let (sa, ba) = (source[3], backdrop[3]);
    // The share of the source and of the backdrop, for Porter and Duff.
    let shares = match mode {
        0 => Some((0.0, 0.0)),
        1 => Some((1.0, 0.0)),
        2 => Some((0.0, 1.0)),
        3 => Some((1.0, 1.0 - sa)),
        4 => Some((1.0 - ba, 1.0)),
        5 => Some((ba, 0.0)),
        6 => Some((0.0, sa)),
        7 => Some((1.0 - ba, 0.0)),
        8 => Some((0.0, 1.0 - sa)),
        9 => Some((ba, 1.0 - sa)),
        10 => Some((1.0 - ba, sa)),
        11 => Some((1.0 - ba, 1.0 - sa)),
        12 => Some((1.0, 1.0)),
        _ => None,
    };
    if let Some((s, b)) = shares {
        return std::array::from_fn(|i| (source[i] * s + backdrop[i] * b).clamp(0.0, 1.0));
    }
    // The blend modes mix the colours where both are.
    let straight = |color: [f32; 4]| -> [f32; 3] {
        std::array::from_fn(|i| {
            if color[3] > 0.0 {
                color[i] / color[3]
            } else {
                0.0
            }
        })
    };
    let (s, b) = (straight(source), straight(backdrop));
    let mixed: [f32; 3] = match mode {
        24 => with_luminance(with_saturation(s, saturation(b)), luminance(b)),
        25 => with_luminance(with_saturation(b, saturation(s)), luminance(b)),
        26 => with_luminance(s, luminance(b)),
        27 => with_luminance(b, luminance(s)),
        _ => std::array::from_fn(|i| blend(mode, s[i], b[i])),
    };
    let alpha = sa + ba * (1.0 - sa);
    let color = |i: usize| {
        source[i] * (1.0 - ba) + backdrop[i] * (1.0 - sa) + mixed[i].clamp(0.0, 1.0) * sa * ba
    };
    [color(0), color(1), color(2), alpha]
}

/// One channel of a separable blend mode.
fn blend(mode: c_int, s: f32, b: f32) -> f32 {
    let screen = |s: f32, b: f32| s + b - s * b;
    let hard_light = |s: f32, b: f32| {
        if s <= 0.5 {
            b * 2.0 * s
        } else {
            screen(2.0 * s - 1.0, b)
        }
    };
    match mode {
        13 => screen(s, b),
        14 => hard_light(b, s),
        15 => s.min(b),
        16 => s.max(b),
        17 if b == 0.0 => 0.0,
        17 => (b / (1.0 - s).max(1e-6)).min(1.0),
        18 if b == 1.0 => 1.0,
        18 => 1.0 - ((1.0 - b) / s.max(1e-6)).min(1.0),
        19 => hard_light(s, b),
        20 if s <= 0.5 => b - (1.0 - 2.0 * s) * b * (1.0 - b),
        20 => {
            let d = if b <= 0.25 {
                ((16.0 * b - 12.0) * b + 4.0) * b
            } else {
                b.sqrt()
            };
            b + (2.0 * s - 1.0) * (d - b)
        }
        21 => (b - s).abs(),
        22 => b + s - 2.0 * b * s,
        23 => b * s,
        _ => s,
    }
}

fn luminance([r, g, b]: [f32; 3]) -> f32 {
    0.3 * r + 0.59 * g + 0.11 * b
}

fn saturation(color: [f32; 3]) -> f32 {
    color.into_iter().fold(f32::MIN, f32::max) - color.into_iter().fold(f32::MAX, f32::min)
}

fn with_luminance(color: [f32; 3], wanted: f32) -> [f32; 3] {
    let change = wanted - luminance(color);
    let mut color = color.map(|c| c + change);
    let lum = luminance(color);
    let low = color.into_iter().fold(f32::MAX, f32::min);
    let high = color.into_iter().fold(f32::MIN, f32::max);
    if low < 0.0 {
        color = color.map(|c| lum + (c - lum) * lum / (lum - low));
    }
    if high > 1.0 {
        color = color.map(|c| lum + (c - lum) * (1.0 - lum) / (high - lum));
    }
    color
}

fn with_saturation(color: [f32; 3], wanted: f32) -> [f32; 3] {
    let low = color.into_iter().fold(f32::MAX, f32::min);
    let range = saturation(color);
    color.map(|c| {
        if range > 0.0 {
            (c - low) * wanted / range
        } else {
            0.0
        }
    })
}

/// The steps painted at `size_px` pixels per em: premultiplied RGBA with its
/// place. `None` when nothing is clipped, so nothing has a size, or a step
/// cannot be followed.
pub(crate) fn render(
    steps: &[Step],
    size_px: f32,
    outlines: &mut impl Outlines,
) -> Option<(Frame, Vec<[u8; 4]>)> {
    let scale = size_px / 1000.0;
    let base = [scale, 0.0, 0.0, scale, 0.0, 0.0];
    let frame = frame(steps, base, outlines)?;
    let length = frame.width * frame.height;
    let mut transforms = vec![base];
    // How much of each pixel every clip so far lets through.
    let mut clips: Vec<Vec<u8>> = vec![vec![255; length]];
    let mut layers = vec![vec![[0.0f32; 4]; length]];
    for step in steps {
        let current = *transforms.last()?;
        match step {
            &Step::PushTransform(transform) => transforms.push(then(current, transform)),
            Step::PopTransform => {
                transforms.pop();
            }
            &Step::ClipGlyph(glyph) => {
                if clips.len() > MAX_DEPTH {
                    return None;
                }
                let mut covered = outlines.cover(glyph, current, frame)?;
                for (pixel, &outer) in covered.iter_mut().zip(clips.last()?) {
                    *pixel = ((u16::from(*pixel) * u16::from(outer) + 127) / 255) as u8;
                }
                clips.push(covered);
            }
            &Step::ClipRectangle([x0, y0, x1, y1]) => {
                if clips.len() > MAX_DEPTH {
                    return None;
                }
                // By the middle of each pixel.
                let inverse = invert(current);
                let mut mask = clips.last()?.clone();
                for (index, pixel) in mask.iter_mut().enumerate() {
                    let inside = inverse.is_some_and(|inverse| {
                        let (x, y) = middle(frame, index);
                        let (x, y) = apply(inverse, x, y);
                        (x0..=x1).contains(&x) && (y0..=y1).contains(&y)
                    });
                    if !inside {
                        *pixel = 0;
                    }
                }
                clips.push(mask);
            }
            Step::PopClip => {
                if clips.len() > 1 {
                    clips.pop();
                }
            }
            Step::Fill(fill) => {
                let Some(inverse) = invert(current) else {
                    continue;
                };
                let layer = layers.last_mut()?;
                for (index, (pixel, &mask)) in layer.iter_mut().zip(clips.last()?).enumerate() {
                    if mask == 0 {
                        continue;
                    }
                    let (x, y) = middle(frame, index);
                    let (x, y) = apply(inverse, x, y);
                    let share = f32::from(mask) / 255.0;
                    let source = fill.at(x, y).map(|c| c * share);
                    *pixel = composite(3, source, *pixel);
                }
            }
            Step::PushGroup => {
                if layers.len() > MAX_DEPTH {
                    return None;
                }
                layers.push(vec![[0.0; 4]; length]);
            }
            &Step::PopGroup(mode) => {
                if layers.len() < 2 {
                    return None;
                }
                let group = layers.pop()?;
                for (pixel, source) in layers.last_mut()?.iter_mut().zip(group) {
                    *pixel = composite(mode, source, *pixel);
                }
            }
        }
    }
    let byte = |value: f32| (value * 255.0 + 0.5) as u8;
    let pixels = layers.swap_remove(0);
    Some((frame, pixels.into_iter().map(|p| p.map(byte)).collect()))
}

/// The middle of the pixel at `index`, from the pen, y up.
fn middle(frame: Frame, index: usize) -> (f32, f32) {
    (
        frame.left as f32 + (index % frame.width) as f32 + 0.5,
        frame.top as f32 - (index / frame.width) as f32 - 0.5,
    )
}

/// What the callbacks fill.
struct Record<'a> {
    paint: &'a Paint,
    steps: Vec<Step>,
}

impl Record<'_> {
    fn push(&mut self, step: Step) {
        // One more than allowed tells that the glyph is not to be drawn.
        if self.steps.len() <= MAX_STEPS {
            self.steps.push(step);
        }
    }
}

/// # Safety
///
/// `data` is the `Record` given to `hb_font_paint_glyph`, borrowed by nothing
/// else during the call.
unsafe fn record<'a>(data: *mut c_void) -> &'a mut Record<'a> {
    &mut *data.cast::<Record<'a>>()
}

/// A colour of HarfBuzz, `0xBBGGRRAA`, as straight RGBA. That of the text is
/// black.
fn color(foreground: c_int, color: u32) -> [f32; 4] {
    let [b, g, r, a] = color.to_be_bytes().map(|c| f32::from(c) / 255.0);
    if foreground != 0 {
        [0.0, 0.0, 0.0, a]
    } else {
        [r, g, b, a]
    }
}

/// # Safety
///
/// `line` is a colour line that HarfBuzz passes to a gradient callback.
unsafe fn colors(paint: &Paint, line: *mut HbColorLine) -> Line {
    let mut count: c_uint = 0;
    let total =
        (paint.hb_color_line_get_color_stops)(line, 0, &mut count, std::ptr::null_mut()).min(256);
    let mut stops = vec![HbColorStop::default(); total as usize];
    count = total;
    (paint.hb_color_line_get_color_stops)(line, 0, &mut count, stops.as_mut_ptr());
    stops.truncate(count as usize);
    let mut stops: Vec<_> = stops
        .into_iter()
        .map(|stop| (stop.offset, color(stop.is_foreground, stop.color)))
        .collect();
    stops.sort_by(|a, b| a.0.total_cmp(&b.0));
    Line {
        stops,
        extend: (paint.hb_color_line_get_extend)(line),
    }
}

/// The callbacks, each with the signature HarfBuzz calls them with. `data` is
/// always the `Record` of the glyph being painted.
mod callbacks {
    use super::*;

    pub(super) unsafe extern "C" fn push_transform(
        _: *mut PaintFuncs,
        data: *mut c_void,
        xx: f32,
        yx: f32,
        xy: f32,
        yy: f32,
        dx: f32,
        dy: f32,
        _: *mut c_void,
    ) {
        record(data).push(Step::PushTransform([xx, yx, xy, yy, dx, dy]));
    }

    pub(super) unsafe extern "C" fn pop_transform(
        _: *mut PaintFuncs,
        data: *mut c_void,
        _: *mut c_void,
    ) {
        record(data).push(Step::PopTransform);
    }

    pub(super) unsafe extern "C" fn push_clip_glyph(
        _: *mut PaintFuncs,
        data: *mut c_void,
        glyph: u32,
        _: *mut HbFont,
        _: *mut c_void,
    ) {
        record(data).push(Step::ClipGlyph(glyph));
    }

    pub(super) unsafe extern "C" fn push_clip_rectangle(
        _: *mut PaintFuncs,
        data: *mut c_void,
        xmin: f32,
        ymin: f32,
        xmax: f32,
        ymax: f32,
        _: *mut c_void,
    ) {
        record(data).push(Step::ClipRectangle([xmin, ymin, xmax, ymax]));
    }

    pub(super) unsafe extern "C" fn pop_clip(
        _: *mut PaintFuncs,
        data: *mut c_void,
        _: *mut c_void,
    ) {
        record(data).push(Step::PopClip);
    }

    pub(super) unsafe extern "C" fn solid(
        _: *mut PaintFuncs,
        data: *mut c_void,
        foreground: c_int,
        value: u32,
        _: *mut c_void,
    ) {
        record(data).push(Step::Fill(Fill::Solid(color(foreground, value))));
    }

    pub(super) unsafe extern "C" fn linear(
        _: *mut PaintFuncs,
        data: *mut c_void,
        line: *mut HbColorLine,
        x0: f32,
        y0: f32,
        x1: f32,
        y1: f32,
        x2: f32,
        y2: f32,
        _: *mut c_void,
    ) {
        let record = record(data);
        let line = colors(record.paint, line);
        record.push(Step::Fill(Fill::Linear([x0, y0, x1, y1, x2, y2], line)));
    }

    pub(super) unsafe extern "C" fn radial(
        _: *mut PaintFuncs,
        data: *mut c_void,
        line: *mut HbColorLine,
        x0: f32,
        y0: f32,
        r0: f32,
        x1: f32,
        y1: f32,
        r1: f32,
        _: *mut c_void,
    ) {
        let record = record(data);
        let line = colors(record.paint, line);
        record.push(Step::Fill(Fill::Radial([x0, y0, r0, x1, y1, r1], line)));
    }

    pub(super) unsafe extern "C" fn sweep(
        _: *mut PaintFuncs,
        data: *mut c_void,
        line: *mut HbColorLine,
        x: f32,
        y: f32,
        start: f32,
        end: f32,
        _: *mut c_void,
    ) {
        let record = record(data);
        let line = colors(record.paint, line);
        record.push(Step::Fill(Fill::Sweep([x, y, start, end], line)));
    }

    pub(super) unsafe extern "C" fn push_group(
        _: *mut PaintFuncs,
        data: *mut c_void,
        _: *mut c_void,
    ) {
        record(data).push(Step::PushGroup);
    }

    pub(super) unsafe extern "C" fn pop_group(
        _: *mut PaintFuncs,
        data: *mut c_void,
        mode: c_int,
        _: *mut c_void,
    ) {
        record(data).push(Step::PopGroup(mode));
    }
}

/// The table of callbacks, made once and kept.
pub(crate) fn funcs(paint: &Paint) -> *mut PaintFuncs {
    macro_rules! set {
        ($funcs:ident, $setter:ident, $callback:ident) => {
            (paint.$setter)(
                $funcs,
                callbacks::$callback as *const c_void,
                std::ptr::null_mut(),
                std::ptr::null(),
            )
        };
    }
    // SAFETY: a new table; each callback has the signature of its setter, and
    // takes no user data.
    unsafe {
        let funcs = (paint.hb_paint_funcs_create)();
        set!(
            funcs,
            hb_paint_funcs_set_push_transform_func,
            push_transform
        );
        set!(funcs, hb_paint_funcs_set_pop_transform_func, pop_transform);
        set!(
            funcs,
            hb_paint_funcs_set_push_clip_glyph_func,
            push_clip_glyph
        );
        set!(
            funcs,
            hb_paint_funcs_set_push_clip_rectangle_func,
            push_clip_rectangle
        );
        set!(funcs, hb_paint_funcs_set_pop_clip_func, pop_clip);
        set!(funcs, hb_paint_funcs_set_color_func, solid);
        set!(funcs, hb_paint_funcs_set_linear_gradient_func, linear);
        set!(funcs, hb_paint_funcs_set_radial_gradient_func, radial);
        set!(funcs, hb_paint_funcs_set_sweep_gradient_func, sweep);
        set!(funcs, hb_paint_funcs_set_push_group_func, push_group);
        set!(funcs, hb_paint_funcs_set_pop_group_func, pop_group);
        funcs
    }
}

/// The steps of a glyph; `None` when there are too many.
///
/// # Safety
///
/// `font` is a live font, used by no other thread during the call, and `funcs`
/// came from [`funcs`] of the same `paint`.
pub(crate) unsafe fn steps(
    paint: &Paint,
    funcs: *mut PaintFuncs,
    font: *mut HbFont,
    glyph: u32,
) -> Option<Vec<Step>> {
    let mut record = Record {
        paint,
        steps: Vec::new(),
    };
    // The first palette, and black for the colour of the text.
    (paint.hb_font_paint_glyph)(
        font,
        glyph,
        funcs,
        (&mut record as *mut Record).cast(),
        0,
        0x0000_00ff,
    );
    (record.steps.len() <= MAX_STEPS).then_some(record.steps)
}

#[cfg(test)]
mod tests {
    use super::*;

    /// Every glyph is a square of 1000 by 1000.
    struct Squares;

    impl Outlines for Squares {
        fn bounds(&mut self, _: u32) -> Option<[f32; 4]> {
            Some([0.0, 0.0, 1000.0, 1000.0])
        }

        fn cover(&mut self, _: u32, transform: Affine, frame: Frame) -> Option<Vec<u8>> {
            let inverse = invert(transform)?;
            Some(
                (0..frame.width * frame.height)
                    .map(|index| {
                        let (x, y) = middle(frame, index);
                        let (x, y) = apply(inverse, x, y);
                        let inside = (0.0..=1000.0).contains(&x) && (0.0..=1000.0).contains(&y);
                        u8::from(inside) * 255
                    })
                    .collect(),
            )
        }
    }

    const RED: [f32; 4] = [1.0, 0.0, 0.0, 1.0];
    const BLUE: [f32; 4] = [0.0, 0.0, 1.0, 1.0];

    fn line(extend: c_int) -> Line {
        Line {
            stops: vec![(0.0, RED), (1.0, BLUE)],
            extend,
        }
    }

    fn painted(steps: &[Step]) -> (Frame, Vec<[u8; 4]>) {
        render(steps, 4.0, &mut Squares).expect("painted")
    }

    #[test]
    fn a_clip_is_filled_and_transforms_move_it() {
        let (frame, pixels) = painted(&[
            Step::ClipGlyph(1),
            Step::Fill(Fill::Solid(RED)),
            Step::PopClip,
            Step::PushTransform([0.5, 0.0, 0.0, 0.5, 1000.0, 0.0]),
            Step::ClipRectangle([0.0, 0.0, 1000.0, 1000.0]),
            Step::Fill(Fill::Solid(BLUE)),
        ]);
        assert_eq!(
            (frame.left, frame.top, frame.width, frame.height),
            (0, 4, 6, 4)
        );
        let pixel = |x: usize, y: usize| pixels[y * 6 + x];
        assert_eq!(pixel(0, 0), [255, 0, 0, 255]);
        assert_eq!(pixel(4, 3), [0, 0, 255, 255]);
        assert_eq!(pixel(4, 0), [0; 4]);
        // Nothing to clip, nothing with a size.
        assert!(render(&[Step::Fill(Fill::Solid(RED))], 4.0, &mut Squares).is_none());
    }

    #[test]
    fn gradients_run_and_extend() {
        let at = |fill: &Fill, x, y| fill.at(x, y).map(|c| (c * 100.0).round() as i32);
        let linear = |extend| Fill::Linear([0.0, 0.0, 100.0, 0.0, 0.0, 100.0], line(extend));
        assert_eq!(at(&linear(0), 25.0, 70.0), [75, 0, 25, 100]);
        assert_eq!(at(&linear(0), 250.0, 0.0), [0, 0, 100, 100]);
        assert_eq!(at(&linear(1), 125.0, 0.0), [75, 0, 25, 100]);
        assert_eq!(at(&linear(2), 125.0, 0.0), [25, 0, 75, 100]);
        // A third point that is not at right angles turns the gradient.
        let turned = Fill::Linear([0.0, 0.0, 100.0, 0.0, 100.0, 100.0], line(0));
        assert_eq!(at(&turned, 50.0, 50.0), [100, 0, 0, 100]);
        let radial = Fill::Radial([0.0, 0.0, 0.0, 0.0, 0.0, 100.0], line(0));
        assert_eq!(at(&radial, 0.0, 75.0), [25, 0, 75, 100]);
        let sweep = Fill::Sweep([0.0, 0.0, 0.0, std::f32::consts::PI], line(0));
        assert_eq!(at(&sweep, 0.0, 10.0), [50, 0, 50, 100]);
    }

    #[test]
    fn groups_are_composed_by_their_mode() {
        let group = |mode| {
            let pixels = painted(&[
                Step::ClipGlyph(1),
                Step::Fill(Fill::Solid([1.0, 0.5, 0.0, 1.0])),
                Step::PushGroup,
                Step::Fill(Fill::Solid([0.5, 0.5, 1.0, 1.0])),
                Step::PopGroup(mode),
            ])
            .1;
            pixels[0]
        };
        // Source over, destination, clear, multiply, screen, difference.
        assert_eq!(group(3), [128, 128, 255, 255]);
        assert_eq!(group(2), [255, 128, 0, 255]);
        assert_eq!(group(0), [0; 4]);
        assert_eq!(group(23), [128, 64, 0, 255]);
        assert_eq!(group(13), [255, 191, 255, 255]);
        assert_eq!(group(21), [128, 0, 255, 255]);
        for mode in 14..28 {
            assert_eq!(group(mode)[3], 255, "{mode}");
        }
    }

    #[test]
    fn colors_of_harfbuzz_are_blue_first() {
        assert_eq!(color(0, 0x0000_ffff), RED);
        assert_eq!(color(1, 0x0000_ffff), [0.0, 0.0, 0.0, 1.0]);
    }
}
