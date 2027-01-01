//! Generic shadcn-aligned `Skeleton` atom (#582): a muted placeholder whose
//! opacity pulses. Fill, radius and pulse are generated from the measured
//! reference.

use std::time::Duration;

use mikui_runtime::animation::reduced_motion;
use mikui_style::measured::shadcn_nova::skeleton::{ROOT_OPACITY, ROOT_SURFACE};

use crate::bridge::WgpuRenderCtx;
use crate::fade::Fade;
use crate::scene::{NodeTransform, Quad, Scene};
use crate::theme::WgpuTheme;
use crate::types::{CornerRadii, Rect};

/// Emit the still placeholder into `scene` at `rect`.
pub fn skeleton(scene: &mut Scene, rect: Rect, theme: &WgpuTheme) {
    scene.quad(Quad {
        rect,
        fill: crate::walker::preformatted::color(ROOT_SURFACE.fill, theme),
        corner_radii: CornerRadii::all(ROOT_SURFACE.radius),
        stroke: None,
    });
}

/// The placeholder inside its own transform, whose opacity is the pulse.
pub(crate) fn paint(ctx: &mut WgpuRenderCtx<'_>, rect: Rect, radius: Option<f32>) {
    // A browser canvas is redrawn at the host's time. A native shell changes
    // the retained transform instead.
    let elapsed = ctx
        .registry
        .animation_seconds
        .filter(|_| cfg!(target_arch = "wasm32") && !reduced_motion())
        .map(|seconds| Duration::try_from_secs_f32(seconds).unwrap_or_default());
    let fill = crate::walker::preformatted::color(ROOT_SURFACE.fill, ctx.theme);
    let fade = Fade {
        fill,
        backdrop: ctx.current_background,
        space: ctx.blend_space,
    };
    let opacity = elapsed.map_or(1.0, |elapsed| {
        fade.painted(ROOT_OPACITY.value_at(elapsed, 1.0))
    });
    #[cfg(native_shell)]
    if let Some(slots) = ctx.registry.animation_slots.borrow_mut().as_mut() {
        slots.push((
            ctx.scene.primitives.len(),
            crate::app::animation::Motion::Fade {
                rect,
                fade,
                animation: &ROOT_OPACITY,
            },
        ));
    }
    ctx.scene.push_transform(NodeTransform {
        pivot: rect.center(),
        rotation: 0.0,
        scale: 1.0,
        opacity,
    });
    skeleton(ctx.scene, rect, ctx.theme);
    if let (Some(radius), Some(crate::scene::Primitive::Quad(quad))) =
        (radius, ctx.scene.primitives.last_mut())
    {
        quad.corner_radii = CornerRadii::all(radius);
    }
    ctx.scene.pop_transform();
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::scene::Primitive;
    use crate::types::{Point, Size};

    #[test]
    fn emits_exactly_one_filled_quad() {
        let theme = WgpuTheme::default();
        let rect = Rect::new(Point::new(0.0, 0.0), Size::new(100.0, 16.0));
        let mut s = Scene::new(Size::new(200.0, 80.0));
        skeleton(&mut s, rect, &theme);
        let quads: Vec<&Quad> = s
            .primitives
            .iter()
            .filter_map(|p| match p {
                Primitive::Quad(q) => Some(q),
                _ => None,
            })
            .collect();
        assert_eq!(quads.len(), 1);
        assert_eq!(quads[0].fill, theme.tokens.muted);
        assert!(quads[0].stroke.is_none());
    }
}
