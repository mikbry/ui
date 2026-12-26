#![cfg(all(feature = "winit", not(target_arch = "wasm32")))]

use mikui_core::components::{Mikui, Skeleton};
use mikui_graphics::{types::Primitive, WgpuApp, WgpuRendererRegistry};
use mikui_runtime::set_reduced_motion;

// The only test of this process, which changes its motion preference.
#[test]
fn reduced_motion_paints_one_still_frame_of_the_placeholder() {
    let core = Mikui::new().child(Skeleton::new());
    let mut app = WgpuApp::with_app_tree(core, WgpuRendererRegistry::with_defaults());
    app.set_surface_size(128, 64, 1.0);
    let opacity = |app: &WgpuApp| {
        app.scene().primitives.iter().find_map(|p| match p {
            Primitive::PushTransform(t) => Some(t.opacity),
            _ => None,
        })
    };
    assert!(app.update_frame());
    std::thread::sleep(std::time::Duration::from_millis(300));
    assert!(app.update_frame());
    assert!(opacity(&app).unwrap() < 1.0);

    set_reduced_motion(true);
    assert!(app.update_frame()); // the still frame
    assert_eq!(opacity(&app), Some(1.0));
    std::thread::sleep(std::time::Duration::from_millis(50));
    assert!(!app.update_frame());

    set_reduced_motion(false);
    assert!(app.update_frame());
}
