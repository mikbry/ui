#![cfg(all(feature = "winit", not(target_arch = "wasm32")))]

use mikui_core::components::{Mikui, Spinner};
use mikui_graphics::{WgpuApp, WgpuRendererRegistry};
use mikui_runtime::set_reduced_motion;

// Keep the process-wide motion preference isolated from other animation tests.
#[test]
fn spinner_resumes_only_when_the_transformed_stroke_is_visible() {
    let mut core = Mikui::new().child(Spinner::new());
    let root = core.tree().root();
    core.tree_mut().set_scale(root, 1.65);
    let mut app = WgpuApp::with_app_tree(core, WgpuRendererRegistry::with_defaults());
    app.set_surface_size(64, 64, 1.0);
    let core = app.core().unwrap().clone();
    assert!(app.update_frame());

    set_reduced_motion(true);
    assert!(app.update_frame()); // one neutral frame
    assert!(!app.update_frame());
    core.borrow_mut().tree_mut().set_scale(root, 1.8);
    assert!(app.update_frame());
    set_reduced_motion(false);
    assert!(!app.update_frame());

    core.borrow_mut().tree_mut().set_scale(root, 1.65);
    core.borrow_mut().tree_mut().set_opacity(root, 0.0);
    assert!(app.update_frame());
    set_reduced_motion(true);
    assert!(!app.update_frame());
    core.borrow_mut().tree_mut().set_opacity(root, 0.5);
    assert!(app.update_frame());
    assert!(!app.update_frame());
    set_reduced_motion(false);
    assert!(app.update_frame());
}
