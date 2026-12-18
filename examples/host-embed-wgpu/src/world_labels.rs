use mikui_core::overlay::Side;
use mikui_core::world_anchor::{ProjectedAnchor, WorldAnchor, WorldAnchorLayout};
use mikui_graphics::components::badge;
use mikui_graphics::{BadgeSize, BadgeVariant, Point, Scene, Size, WgpuTheme};

use super::{from_core_rect, mat4, to_core_point, to_core_size};

pub(super) fn cube_mvp(viewport: Size, elapsed_secs: f32) -> mat4::Mat4 {
    let model = mat4::rotation_y(elapsed_secs * 0.6);
    let view = mat4::look_at_rh([2.2, 1.8, 2.6], [0.0, 0.0, 0.0], [0.0, 1.0, 0.0]);
    let aspect = if viewport.width > 0.0 && viewport.height > 0.0 {
        viewport.width / viewport.height
    } else {
        1.0
    };
    let projection = mat4::perspective(60f32.to_radians(), aspect, 0.1, 100.0);
    mat4::mul(projection, mat4::mul(view, model))
}

fn project(point: [f32; 3], mvp: mat4::Mat4, viewport: Size) -> ProjectedAnchor {
    let [x, y, z] = point;
    let clip = |row| mvp[0][row] * x + mvp[1][row] * y + mvp[2][row] * z + mvp[3][row];
    let w = clip(3);
    if w <= 0.0 {
        return ProjectedAnchor::BehindCamera;
    }

    // WGPU's NDC has an upward Y axis. The embedded scene uses logical
    // pixels measured down from the top of the viewport.
    ProjectedAnchor::InFront(to_core_point(Point::new(
        (0.5 + 0.5 * clip(0) / w) * viewport.width,
        (0.5 - 0.5 * clip(1) / w) * viewport.height,
    )))
}

pub(super) fn draw(
    scene: &mut Scene,
    mvp: mat4::Mat4,
    theme: &WgpuTheme,
    layout: &mut WorldAnchorLayout,
) {
    // The cube's two nearby labels can overlap in projection. The orbiting
    // point also passes off-screen and behind the camera as the model turns.
    let labels = [
        ("Cube", [0.26, 1.0, 0.28]),
        ("Inspect", [0.38, 0.98, 0.38]),
        ("Orbit", [2.2, 1.8, 4.0]),
    ];
    let anchors = labels.map(|(_, point)| WorldAnchor {
        projection: project(point, mvp, scene.viewport),
        size: to_core_size(Size::new(72.0, 24.0)),
        side: Side::Top,
        gap: 6.0,
    });

    let placements = layout.place(to_core_size(scene.viewport), &anchors);
    for ((label, _), &placement) in labels.into_iter().zip(placements) {
        if let Some(rect) = placement {
            badge(
                scene,
                from_core_rect(rect),
                label,
                BadgeVariant::Default,
                BadgeSize::Sm,
                theme,
            );
        }
    }
}
