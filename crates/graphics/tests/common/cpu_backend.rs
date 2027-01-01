//! A small backend that draws on the CPU, for tests: the second
//! implementation of [`Backend`] beside the GPU one. It draws ordered
//! rectangles and text and refuses everything else.
//!
//! How it draws, so that an expected picture can be written by hand:
//! - One scene unit is one pixel; pixel `(x, y)` is covered by a shape when
//!   its centre `(x + 0.5, y + 0.5)` lies inside it. No partial coverage
//!   except what a glyph's own triangles carry in their alpha.
//! - Primitives are drawn in their order, each over what is there
//!   (source-over), blended in linear light; the frame holds straight sRGB.
//! - `PushClip` and `PopClip` cut to a rectangle, intersected with the
//!   clips around it.
//! - The caller clears the frame; nothing is submitted or presented.

// A test takes what it needs from here.
#![allow(dead_code)]

use mikui_graphics::scene::{Backend, Primitive, Scene};
use mikui_graphics::types::{rect_contains_rounded, Color, GuiTriangle, Point, QuadAA, Rect, Size};
use mikui_text::TextSystem;

/// Pixels the CPU backend draws into: `width * height` RGBA8 values, rows
/// from the top, straight (not premultiplied) sRGB.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct CpuFrame {
    pub width: u32,
    pub height: u32,
    pub rgba: Vec<u8>,
}

impl CpuFrame {
    /// A frame filled with `clear`.
    pub fn new(width: u32, height: u32, clear: [u8; 4]) -> Self {
        let rgba = clear
            .iter()
            .copied()
            .cycle()
            .take(width as usize * height as usize * 4)
            .collect();
        Self {
            width,
            height,
            rgba,
        }
    }

    /// The colour at `(x, y)`.
    pub fn pixel(&self, x: u32, y: u32) -> [u8; 4] {
        let at = (y as usize * self.width as usize + x as usize) * 4;
        [
            self.rgba[at],
            self.rgba[at + 1],
            self.rgba[at + 2],
            self.rgba[at + 3],
        ]
    }
}

/// A primitive that this backend does not draw. It is an error, never a
/// silent gap in the picture.
#[derive(Debug, Clone, PartialEq, Eq)]
pub enum CpuBackendError {
    /// The primitive at this index of the scene, by its name.
    Unsupported {
        index: usize,
        primitive: &'static str,
    },
    /// A `PopClip` without its `PushClip`, or a clip left open.
    UnbalancedClip { index: usize },
}

/// The CPU backend. It keeps nothing between frames.
#[derive(Debug, Default)]
pub struct CpuBackend;

impl Backend for CpuBackend {
    type Frame<'frame> = &'frame mut CpuFrame;
    type Error = CpuBackendError;

    fn draw(
        &mut self,
        scene: &Scene,
        text: &dyn TextSystem,
        frame: Self::Frame<'_>,
    ) -> Result<(), Self::Error> {
        let whole = Rect::new(
            Point::new(0.0, 0.0),
            Size::new(frame.width as f32, frame.height as f32),
        );
        let mut clips = vec![whole];
        for (index, primitive) in scene.primitives.iter().enumerate() {
            match primitive {
                Primitive::PushClip(rect) => {
                    let around = *clips.last().expect("the frame itself");
                    clips.push(around.intersect(*rect));
                }
                Primitive::PopClip => {
                    if clips.len() == 1 {
                        return Err(CpuBackendError::UnbalancedClip { index });
                    }
                    clips.pop();
                }
                Primitive::Quad(_) | Primitive::Text(_) | Primitive::PositionedText { .. } => {
                    let clip = *clips.last().expect("the frame itself");
                    let triangles = mikui_graphics::tessellate_primitives(
                        std::slice::from_ref(primitive),
                        text,
                        1.0,
                    );
                    for triangle in &triangles {
                        fill(frame, clip, triangle);
                    }
                }
                other => {
                    return Err(CpuBackendError::Unsupported {
                        index,
                        primitive: name(other),
                    });
                }
            }
        }
        if clips.len() != 1 {
            return Err(CpuBackendError::UnbalancedClip {
                index: scene.primitives.len(),
            });
        }
        Ok(())
    }
}

fn name(primitive: &Primitive) -> &'static str {
    match primitive {
        Primitive::Shadow(_) => "Shadow",
        Primitive::Quad(_) => "Quad",
        Primitive::Text(_) => "Text",
        Primitive::PositionedText { .. } => "PositionedText",
        Primitive::Icon(_) => "Icon",
        Primitive::Image(_) => "Image",
        Primitive::Scrim(_) => "Scrim",
        Primitive::Backdrop(_) => "Backdrop",
        Primitive::BackdropWithShadow { .. } => "BackdropWithShadow",
        Primitive::PushClip(_) => "PushClip",
        Primitive::PushSelectionPass(..) => "PushSelectionPass",
        Primitive::PushClipRounded(..) => "PushClipRounded",
        Primitive::PopClip => "PopClip",
        Primitive::PushTransform(_) => "PushTransform",
        Primitive::PopTransform => "PopTransform",
        Primitive::PushLayer(_) => "PushLayer",
        Primitive::PopLayer => "PopLayer",
        #[allow(unreachable_patterns)]
        _ => "a vector primitive",
    }
}

/// Twice the signed area of `a b c`; its sign says on which side `c` lies.
fn edge(a: Point, b: Point, c: Point) -> f32 {
    (b.x - a.x) * (c.y - a.y) - (b.y - a.y) * (c.x - a.x)
}

fn fill(frame: &mut CpuFrame, clip: Rect, triangle: &GuiTriangle) {
    let [a, b, c] = triangle.points;
    let left = a.x.min(b.x).min(c.x).max(clip.origin.x).max(0.0);
    let top = a.y.min(b.y).min(c.y).max(clip.origin.y).max(0.0);
    let right = a.x.max(b.x).max(c.x).min(clip.origin.x + clip.size.width);
    let bottom = a.y.max(b.y).max(c.y).min(clip.origin.y + clip.size.height);
    if right <= left || bottom <= top {
        return;
    }
    let area = edge(a, b, c);
    if area == 0.0 {
        return;
    }
    let (x0, x1) = (left.floor() as u32, (right.ceil() as u32).min(frame.width));
    let (y0, y1) = (top.floor() as u32, (bottom.ceil() as u32).min(frame.height));
    for y in y0..y1 {
        for x in x0..x1 {
            let centre = Point::new(x as f32 + 0.5, y as f32 + 0.5);
            if centre.x < left || centre.x >= right || centre.y < top || centre.y >= bottom {
                continue;
            }
            let (e0, e1, e2) = (edge(a, b, centre), edge(b, c, centre), edge(c, a, centre));
            let inside = if area > 0.0 {
                e0 >= 0.0 && e1 >= 0.0 && e2 >= 0.0
            } else {
                e0 <= 0.0 && e1 <= 0.0 && e2 <= 0.0
            };
            if !inside {
                continue;
            }
            let Some(color) = colour_at(triangle, centre) else {
                continue;
            };
            blend(frame, x, y, color, triangle.opacity);
        }
    }
}

/// The colour of `triangle` at `point`, or `None` outside its rounded shape.
fn colour_at(triangle: &GuiTriangle, point: Point) -> Option<Color> {
    match triangle.aa {
        QuadAA::None => Some(triangle.color),
        QuadAA::Fill { rect, radii } => {
            rect_contains_rounded(rect, radii, point).then_some(triangle.color)
        }
        QuadAA::FillStroke {
            rect,
            radii,
            stroke_color,
            stroke_width,
        } => {
            if !rect_contains_rounded(rect, radii, point) {
                return None;
            }
            let inner = Rect::new(
                Point::new(rect.origin.x + stroke_width, rect.origin.y + stroke_width),
                Size::new(
                    (rect.size.width - 2.0 * stroke_width).max(0.0),
                    (rect.size.height - 2.0 * stroke_width).max(0.0),
                ),
            );
            let mut inner_radii = radii;
            for radius in [
                &mut inner_radii.top_left,
                &mut inner_radii.top_right,
                &mut inner_radii.bottom_right,
                &mut inner_radii.bottom_left,
            ] {
                *radius = (*radius - stroke_width).max(0.0);
            }
            if rect_contains_rounded(inner, inner_radii, point) {
                Some(triangle.color)
            } else {
                Some(stroke_color)
            }
        }
    }
}

fn to_linear(value: u8) -> f32 {
    let v = f32::from(value) / 255.0;
    if v <= 0.04045 {
        v / 12.92
    } else {
        ((v + 0.055) / 1.055).powf(2.4)
    }
}

fn to_srgb(value: f32) -> u8 {
    let v = value.clamp(0.0, 1.0);
    let encoded = if v <= 0.003_130_8 {
        v * 12.92
    } else {
        1.055 * v.powf(1.0 / 2.4) - 0.055
    };
    (encoded * 255.0).round() as u8
}

/// `color` over the pixel at `(x, y)`, in linear light.
fn blend(frame: &mut CpuFrame, x: u32, y: u32, color: Color, opacity: f32) {
    let [r, g, b, alpha] = color.to_linear_rgba();
    let alpha = (alpha * opacity).clamp(0.0, 1.0);
    let at = (y as usize * frame.width as usize + x as usize) * 4;
    let under_alpha = f32::from(frame.rgba[at + 3]) / 255.0;
    let out_alpha = alpha + under_alpha * (1.0 - alpha);
    for (channel, over) in [r, g, b].into_iter().enumerate() {
        let under = to_linear(frame.rgba[at + channel]);
        let mixed = if out_alpha == 0.0 {
            0.0
        } else {
            (over * alpha + under * under_alpha * (1.0 - alpha)) / out_alpha
        };
        frame.rgba[at + channel] = to_srgb(mixed);
    }
    frame.rgba[at + 3] = (out_alpha * 255.0).round() as u8;
}
