//! What a redraw leaves out because its clip hides it: a long list in a
//! scrolled area is mostly such text and draws. Only what is really drawn
//! counts, never the rectangle of a text, which its ink may leave.

use std::cell::Cell;

use super::*;

/// For the tests that compare pictures: what to do the longer way, and what
/// the last frame did.
#[cfg(test)]
#[derive(Debug, Default)]
pub(crate) struct DrawSwitches {
    pub(crate) keep_hidden: bool,
    pub(crate) mask_per_draw: bool,
    #[cfg(feature = "slug")]
    pub(crate) glyphs_per_draw: bool,
    /// Give text the system's weight on every system.
    #[cfg(feature = "slug")]
    pub(crate) weigh_text: bool,
    /// Draws left out.
    pub(crate) skipped: u32,
    /// Texts left unexpanded.
    #[cfg(feature = "slug")]
    pub(crate) unexpanded: u32,
    /// Clip mask bind groups made.
    pub(crate) masks: u32,
}

/// Leaves out the draws that can put nothing in their clip, before any buffer
/// is made for them.
pub(super) struct ClipCull {
    target: [u32; 2],
    keep_all: bool,
    skipped: Cell<u32>,
}

impl ClipCull {
    pub(super) fn new(target: [u32; 2], keep_all: bool) -> Self {
        Self {
            target,
            keep_all,
            skipped: Cell::new(0),
        }
    }

    #[cfg(test)]
    pub(super) fn skipped(&self) -> u32 {
        self.skipped.get()
    }

    /// Whether to make a draw: whether any of the boxes around what it draws
    /// meets the scissor of `clip`.
    pub(super) fn meets(
        &self,
        clip: ActiveClip,
        mut boxes: impl Iterator<Item = [f32; 4]>,
    ) -> bool {
        let meets = self.keep_all || boxes.any(|edges| self.overlaps(clip, edges));
        if !meets {
            self.skipped.set(self.skipped.get() + 1);
        }
        meets
    }

    /// `edges` are `[left, top, right, bottom]` in physical pixels.
    fn overlaps(&self, clip: ActiveClip, [x0, y0, x1, y1]: [f32; 4]) -> bool {
        let [width, height] = self.target;
        resolved_scissor(clip, width, height).is_some_and(|(x, y, width, height)| {
            // One pixel to spare, for the rounding on the way to the GPU.
            let (left, top) = (x as f32 - 1.0, y as f32 - 1.0);
            let (right, bottom) = ((x + width) as f32 + 1.0, (y + height) as f32 + 1.0);
            !(x1 < left || x0 > right || y1 < top || y0 > bottom)
        })
    }
}

/// Grows `edges` to hold the point.
fn include([x0, y0, x1, y1]: [f32; 4], x: f32, y: f32) -> [f32; 4] {
    [x0.min(x), y0.min(y), x1.max(x), y1.max(y)]
}

/// The box around nothing.
const NOTHING: [f32; 4] = [
    f32::INFINITY,
    f32::INFINITY,
    f32::NEG_INFINITY,
    f32::NEG_INFINITY,
];

/// The box around triangle vertices, which are in clip space, in the physical
/// pixels of a target of `size`.
pub(super) fn vertex_box(vertices: &[Vertex], [width, height]: [u32; 2]) -> [f32; 4] {
    vertices.iter().fold(NOTHING, |edges, vertex| {
        let x = (vertex.position[0] + 1.0) * 0.5 * width as f32;
        let y = (1.0 - vertex.position[1]) * 0.5 * height as f32;
        include(edges, x, y)
    })
}

/// The quad of a placed glyph in physical pixels.
#[cfg(feature = "slug")]
pub(super) fn glyph_box(glyph: &PlacedSlugGlyph, pixel_ratio: f32, [x, y]: [f32; 2]) -> [f32; 4] {
    let quad = glyph.quad(pixel_ratio);
    [
        quad.min[0] * x,
        quad.min[1] * y,
        quad.max[0] * x,
        quad.max[1] * y,
    ]
}

#[cfg(feature = "slug")]
pub(super) use text::{InkBoxes, TextCull};

/// Text is left unexpanded by what it drew the last time, not by a guess from
/// its font: the same content, shape and faces draw the same glyphs wherever
/// the text is.
#[cfg(feature = "slug")]
mod text {
    use std::collections::HashMap;

    use mikui_text::{bidi::BaseDirection, FontRegistryRevision};

    use super::*;
    use crate::slug_text::{layout_text, HiddenText};
    use crate::types::{ActiveTransform, FontFaceId, FontWeight, Primitive, Text, TextAlign};

    /// All of a text but its content and place that its glyphs depend on.
    #[derive(Debug, Clone, Copy, PartialEq)]
    struct Shape {
        font: FontFaceId,
        /// Font size, line height, width and height, by their bits.
        sizes: [u32; 4],
        align: TextAlign,
        weight: FontWeight,
        base_direction: BaseDirection,
    }

    impl Shape {
        fn of(text: &Text) -> Self {
            Self {
                font: text.style.font,
                sizes: [
                    text.style.font_size_px,
                    text.style.line_height_px,
                    text.rect.size.width,
                    text.rect.size.height,
                ]
                .map(f32::to_bits),
                align: text.style.align,
                weight: text.style.weight,
                base_direction: text.style.base_direction,
            }
        }
    }

    #[derive(Debug)]
    struct Ink {
        shape: Shape,
        /// The box of what is drawn, from the origin of the text.
        edges: [f32; 4],
        frame: u64,
    }

    /// What holds for all texts of a frame.
    type Faces = (FontRegistryRevision, [Option<FontId>; 3], u32);

    /// The ink of the texts of the last frame.
    #[derive(Debug, Default)]
    pub(in crate::render) struct InkBoxes {
        of: HashMap<String, Vec<Ink>>,
        faces: Option<Faces>,
        frame: u64,
    }

    /// Follows the clips of one expansion.
    pub(in crate::render) struct TextCull<'a> {
        boxes: &'a mut InkBoxes,
        cull: &'a ClipCull,
        text_system: &'a dyn TextSystem,
        pixel_ratios: [f32; 2],
        faces: [Option<FontId>; 3],
        clips: Vec<PhysEdges>,
        logical_clips: Vec<LogicalEdges>,
        /// Set by [`HiddenText::hides`] for the [`HiddenText::drawn`] after it.
        known: bool,
        #[cfg(test)]
        pub(in crate::render) unexpanded: u32,
    }

    impl<'a> TextCull<'a> {
        /// `None` when nothing may be left out: the fonts cannot be told apart
        /// from one frame to the next, or the glyphs are hinted, which makes
        /// them depend on more than [`Shape`] holds.
        pub(in crate::render) fn new(
            boxes: &'a mut InkBoxes,
            cull: &'a ClipCull,
            text_system: &'a dyn TextSystem,
            faces: [Option<FontId>; 3],
            hinting: HintingMode,
            pixel_ratios: [f32; 2],
        ) -> Option<Self> {
            let revision = text_system
                .font_registry_revision()
                .filter(|_| hinting == HintingMode::None && !cull.keep_all)?;
            let holds = Some((revision, faces, pixel_ratios[0].to_bits()));
            if boxes.faces != holds {
                boxes.of.clear();
                boxes.faces = holds;
            }
            boxes.frame += 1;
            Some(Self {
                boxes,
                cull,
                text_system,
                pixel_ratios,
                faces,
                clips: Vec::new(),
                logical_clips: Vec::new(),
                known: false,
                #[cfg(test)]
                unexpanded: 0,
            })
        }
    }

    impl Drop for TextCull<'_> {
        fn drop(&mut self) {
            let frame = self.boxes.frame;
            self.boxes.of.retain(|_, inks| {
                inks.retain(|ink| ink.frame == frame);
                !inks.is_empty()
            });
        }
    }

    impl HiddenText for TextCull<'_> {
        fn see(&mut self, primitive: &Primitive, transform: Option<&ActiveTransform>) {
            if matches!(
                primitive,
                Primitive::PushClip(_)
                    | Primitive::PushClipRounded(..)
                    | Primitive::PushSelectionPass(..)
                    | Primitive::PopClip
            ) {
                let [x, y] = self.pixel_ratios;
                let [width, height] = self.cull.target;
                apply_clip_primitive(
                    primitive,
                    &mut self.clips,
                    &mut self.logical_clips,
                    x,
                    y,
                    width,
                    height,
                    transform,
                );
            }
        }

        fn hides(&mut self, text: &Text) -> bool {
            let shape = Shape::of(text);
            let frame = self.boxes.frame;
            let ink = self
                .boxes
                .of
                .get_mut(text.content.as_str())
                .and_then(|inks| inks.iter_mut().find(|ink| ink.shape == shape));
            self.known = ink.is_some();
            let Some(ink) = ink else {
                return false;
            };
            ink.frame = frame;
            let [x0, y0, x1, y1] = ink.edges;
            let (at, [x, y]) = (text.rect.origin, self.pixel_ratios);
            // Three pixels to spare: a baseline snaps to the pixels, the
            // sums here round, and the box may be of a lighter weight.
            let edges = [
                (at.x + x0) * x - 3.0,
                (at.y + y0) * y - 3.0,
                (at.x + x1) * x + 3.0,
                (at.y + y1) * y + 3.0,
            ];
            let hidden = !self.cull.overlaps(self.clips.last().copied(), edges);
            // Asked for all the same, so that the text system keeps the lines:
            // measuring asks it for them too.
            if hidden {
                let _ = layout_text(text, self.faces, HintingMode::None, self.text_system);
            }
            #[cfg(test)]
            {
                self.unexpanded += u32::from(hidden);
            }
            hidden
        }

        fn drawn(&mut self, text: &Text, expanded: &[Primitive]) {
            if self.known {
                return;
            }
            let (at, ratio) = (text.rect.origin, self.pixel_ratios[0]);
            let mut edges = NOTHING;
            for primitive in expanded {
                match primitive {
                    Primitive::SlugGlyph(glyph) => {
                        let quad = glyph.quad(ratio);
                        for [x, y] in [quad.min, quad.max] {
                            edges = include(edges, x - at.x, y - at.y);
                        }
                    }
                    // Spaces and missing characters: the very triangles
                    // that would be drawn. Opaque, as a transparent one has
                    // none, and the box is kept when the colour changes.
                    Primitive::PositionedText { run, origin, color } => {
                        let opaque = Primitive::PositionedText {
                            run: run.clone(),
                            origin: *origin,
                            color: crate::types::Color { a: 1.0, ..*color },
                        };
                        for triangle in tessellate_primitives_with_scale(
                            std::slice::from_ref(&opaque),
                            self.text_system,
                            ratio,
                            1.0,
                        ) {
                            for point in triangle.points {
                                edges = include(edges, point.x - at.x, point.y - at.y);
                            }
                        }
                    }
                    // Pictures and the rest have no box here.
                    _ => return,
                }
            }
            // Nothing drawn gives no box to judge by.
            if edges == NOTHING {
                return;
            }
            let ink = Ink {
                shape: Shape::of(text),
                edges,
                frame: self.boxes.frame,
            };
            self.boxes
                .of
                .entry(text.content.clone())
                .or_default()
                .push(ink);
        }
    }
}
