//! Explicit native-object input + real Metal readback. No global event posting.
use std::{fs, path::Path};

use dropdown_native::{create_app, Action, Recipe};
use mikui_core::input::Key;
use mikui_graphics::{
    capture_scene_rgba, input_router::RouterKey, OffscreenRenderer, Point, Primitive, Rect, Scene,
    Size, WgpuApp,
};

// Reuse the established owned-window / NSEvent decoder fixture unchanged.
#[cfg(target_os = "macos")]
#[allow(dead_code)]
#[path = "../../../../crates/native/examples/window_probe/appkit.rs"]
mod appkit;

fn key(
    r: &mut Recipe,
    code: u16,
    logical: Option<Key>,
    down: bool,
    repeat: bool,
    shift: bool,
) -> (bool, Option<Action>) {
    let physical = match code {
        53 => RouterKey::Escape,
        48 => RouterKey::Tab,
        other => RouterKey::Other(format!("native:{other}")),
    };
    r.key(physical, logical, down, repeat, shift)
}

#[cfg(target_os = "macos")]
fn native_key(
    r: &mut Recipe,
    window: &appkit::Window<'_>,
    code: u16,
    kind: usize,
    repeat: bool,
    modifiers: usize,
) -> (bool, Option<Action>) {
    let input = window
        .key_input(code, kind, repeat, modifiers, window.number())
        .expect("owned NSEvent");
    let appkit::Input::Key {
        code,
        down,
        repeat,
        modifiers,
    } = input
    else {
        panic!("key snapshot");
    };
    let logical = match code {
        36 => Some(Key::Enter),
        49 => Some(Key::Space),
        123 => Some(Key::Left),
        124 => Some(Key::Right),
        125 => Some(Key::Down),
        126 => Some(Key::Up),
        _ => None,
    };
    key(r, code, logical, down, repeat, modifiers & (1 << 17) != 0)
}

#[cfg(target_os = "macos")]
fn native_click(r: &mut Recipe, window: &appkit::Window<'_>, point: Point) -> Option<Action> {
    // The existing fixture's content view is 513x317, with AppKit Y upwards.
    let point = appkit::Point {
        x: point.x as f64,
        y: 317.0 - point.y as f64,
    };
    let mut action = None;
    for kind in [1, 2] {
        let input = window
            .pointer_input(point, kind, 0, window.number())
            .expect("owned NSEvent");
        let appkit::Input::Pointer { position, down, .. } = input else {
            panic!("pointer snapshot");
        };
        let (x, y) = window.logical_position(position);
        r.pointer_move(Point::new(x as f32, y as f32));
        let result = r.pointer(down);
        assert!(result.0);
        action = result.1;
    }
    action
}

#[cfg(target_os = "macos")]
fn native_focus_regressions(window: &appkit::Window<'_>, size: Size) {
    let mut r = Recipe::default();
    for (code, kind) in [(48, 10), (48, 11), (36, 10), (36, 11)] {
        native_key(&mut r, window, code, kind, false, 0);
    }
    r.scene(size);
    native_key(&mut r, window, 125, 10, false, 0);
    native_key(&mut r, window, 125, 11, false, 0);
    assert_eq!(r.selected(0), Some(2));
    native_key(&mut r, window, 48, 10, false, 0);
    native_key(&mut r, window, 48, 11, false, 0);
    assert!(!r.overlay_open() && r.focus_is_trigger(1));

    for code in [36, 49] {
        let mut r = Recipe::default();
        native_key(&mut r, window, 48, 10, false, 0);
        native_key(&mut r, window, 48, 11, false, 0);
        native_key(&mut r, window, code, 10, false, 0);
        assert!(r.is_open(0));
        r.focus_lost(); // No key-up: it went to another application.
        native_key(&mut r, window, 48, 10, false, 0);
        native_key(&mut r, window, 48, 11, false, 0);
        assert!(r.focus_is_trigger(0));
        assert_eq!(native_key(&mut r, window, code, 10, true, 0).1, None);
        assert!(!r.overlay_open());
        assert_eq!(native_key(&mut r, window, code, 10, false, 0).1, None);
        assert!(r.is_open(0));
        assert_eq!(native_key(&mut r, window, code, 10, true, 0).1, None);
        assert!(r.is_open(0));
        native_key(&mut r, window, code, 11, false, 0);
        assert_eq!(
            native_key(&mut r, window, code, 10, false, 0).1,
            Some(Action {
                mount: 0,
                owner: None,
                index: 0
            })
        );
        native_key(&mut r, window, code, 11, false, 0);
        assert!(!r.overlay_open() && r.focus_is_trigger(0));
    }
}

#[cfg(target_os = "macos")]
fn native_submenu(window: &appkit::Window<'_>, size: Size) {
    let mut r = Recipe::nested();
    for code in [48, 36, 125, 124] {
        assert_eq!(native_key(&mut r, window, code, 10, false, 0), (true, None));
        assert_eq!(native_key(&mut r, window, code, 11, false, 0), (true, None));
        r.scene(size);
    }
    assert_eq!(r.active_submenu(0), Some(1));
    native_key(&mut r, window, 53, 10, false, 0);
    native_key(&mut r, window, 53, 10, true, 0);
    native_key(&mut r, window, 53, 11, false, 0);
    assert!(r.is_open(0));
    assert_eq!(r.active_submenu(0), None);
    r.scene(size);
    let branch = r.row_rect(0, 1).unwrap().center();
    assert_eq!(native_click(&mut r, window, branch), None);
    r.scene(size);
    let leaf = r.submenu_row_rect(0, 2).unwrap().center();
    let action = native_click(&mut r, window, leaf).unwrap();
    assert_eq!(
        action,
        Action {
            mount: 0,
            owner: Some(1),
            index: 2
        }
    );
    assert_eq!(r.action_label(action), "Shared");
    assert!(!r.overlay_open() && r.focus_is_trigger(0));
}

fn snapshot(
    r: &mut Recipe,
    gpu: &OffscreenRenderer,
    app: &WgpuApp,
    out: &Path,
    name: &str,
    size: Size,
) -> Result<Vec<u8>, Box<dyn std::error::Error>> {
    let scene = r.scene(size);
    let pixels = render(gpu, app, &scene)?;
    assert!(pixels.chunks_exact(4).all(|p| p[3] == 255));
    let (width, height) = gpu.size();
    let mut png = png::Encoder::new(
        fs::File::create(out.join(format!("{name}.png")))?,
        width,
        height,
    );
    png.set_color(png::ColorType::Rgba);
    png.set_depth(png::BitDepth::Eight);
    png.write_header()?.write_image_data(&pixels)?;
    Ok(pixels)
}

fn render(
    gpu: &OffscreenRenderer,
    app: &WgpuApp,
    scene: &Scene,
) -> Result<Vec<u8>, mikui_graphics::OffscreenError> {
    #[cfg(feature = "slug")]
    let font = app.slug_font_id();
    #[cfg(not(feature = "slug"))]
    let font = None;
    capture_scene_rgba(gpu, scene, app.text_system().as_ref(), font)
}

fn changed(a: &[u8], b: &[u8], rect: Rect, size: Size, width: usize, height: usize) -> usize {
    let x0 = (rect.origin.x / size.width * width as f32).ceil().max(0.0) as usize;
    let y0 = (rect.origin.y / size.height * height as f32)
        .ceil()
        .max(0.0) as usize;
    let x1 = ((rect.origin.x + rect.size.width) / size.width * width as f32)
        .floor()
        .min(width as f32) as usize;
    let y1 = ((rect.origin.y + rect.size.height) / size.height * height as f32)
        .floor()
        .min(height as f32) as usize;
    (y0..y1)
        .flat_map(|y| (x0..x1).map(move |x| (y * width + x) * 4))
        .filter(|&p| a[p..p + 4] != b[p..p + 4])
        .count()
}

fn submenu_pixels(
    gpu: &OffscreenRenderer,
    app: &WgpuApp,
    out: &Path,
    size: Size,
) -> Result<(), Box<dyn std::error::Error>> {
    let mut r = Recipe::nested();
    let tap = |r: &mut Recipe, code, logical: Option<Key>| {
        let action = key(r, code, logical.clone(), true, false, false).1;
        key(r, code, logical, false, false, false);
        action
    };
    tap(&mut r, 48, None);
    tap(&mut r, 36, Some(Key::Enter));
    tap(&mut r, 125, Some(Key::Down));
    let root = snapshot(&mut r, gpu, app, out, "07-branch-focused", size)?;
    tap(&mut r, 124, Some(Key::Right));
    let first = snapshot(&mut r, gpu, app, out, "08-child-first", size)?;
    let panel = r.submenu_panel_rect(0).unwrap();
    let first_row = r.submenu_row_rect(0, 0).unwrap();
    let disabled = r.submenu_row_rect(0, 1).unwrap();
    let last_row = r.submenu_row_rect(0, 2).unwrap();
    let (width, height) = gpu.size();
    let diff =
        |a: &[u8], b: &[u8], rect| changed(a, b, rect, size, width as usize, height as usize);
    assert!(diff(&root, &first, panel) > 500);
    let mut scene = r.scene(size);
    #[cfg(feature = "slug")]
    {
        assert!(app.slug_font_id().is_some());
        let bitmap_text = capture_scene_rgba(gpu, &scene, app.text_system().as_ref(), None)?;
        assert!(diff(&first, &bitmap_text, first_row) > 20);
    }
    scene.primitives.retain(
        |primitive| !matches!(primitive, Primitive::Text(text) if text.content == "Personal"),
    );
    let without_label = render(gpu, app, &scene)?;
    assert!(diff(&first, &without_label, first_row) > 20);

    tap(&mut r, 125, Some(Key::Down));
    let last = snapshot(&mut r, gpu, app, out, "09-child-last", size)?;
    assert!(diff(&first, &last, first_row) > 500);
    assert_eq!(diff(&first, &last, disabled), 0);
    assert!(diff(&first, &last, last_row) > 500);

    tap(&mut r, 123, Some(Key::Left));
    let returned = snapshot(&mut r, gpu, app, out, "10-child-dismissed", size)?;
    assert_eq!(returned, root);
    assert!(r.is_open(0) && r.submenu_panel_rect(0).is_none());
    tap(&mut r, 124, Some(Key::Right));
    assert_eq!(
        tap(&mut r, 36, Some(Key::Enter)),
        Some(Action {
            mount: 0,
            owner: Some(1),
            index: 0
        })
    );
    let closed = snapshot(&mut r, gpu, app, out, "11-child-confirmed", size)?;
    assert!(diff(&first, &closed, panel) > 500);
    assert!(r.focus_is_trigger(0) && !r.overlay_open());
    Ok(())
}

fn main() -> Result<(), Box<dyn std::error::Error>> {
    let out = std::env::args()
        .nth(1)
        .expect("pass evidence output directory");
    let out = Path::new(&out);
    fs::create_dir_all(out)?;
    let backend = if cfg!(target_os = "macos") {
        wgpu::Backends::METAL
    } else {
        wgpu::Backends::VULKAN
    };
    let gpu = OffscreenRenderer::with_backends(backend, 640, 360)?;
    if cfg!(target_os = "macos") {
        assert_eq!(gpu.adapter_info().backend, wgpu::Backend::Metal);
    }
    println!("Actual GPU adapter: {:?}", gpu.adapter_info());
    let mut r = Recipe::default();
    let size = Size::new(640.0, 360.0);
    let app = create_app(r.scene(size));
    let closed = snapshot(&mut r, &gpu, &app, out, "01-closed", size)?;
    key(&mut r, 48, None, true, false, false);
    key(&mut r, 48, None, false, false, false);
    key(&mut r, 36, Some(Key::Enter), true, false, false);
    key(&mut r, 36, Some(Key::Enter), false, false, false);
    let first = snapshot(&mut r, &gpu, &app, out, "02-open-first", size)?;
    let first_rect = r.row_rect(0, 0).unwrap();
    let disabled_rect = r.row_rect(0, 1).unwrap();
    let last_rect = r.row_rect(0, 2).unwrap();
    assert!(changed(&closed, &first, r.panel_rect(0), size, 640, 360) > 500);
    key(&mut r, 125, Some(Key::Down), true, false, false);
    key(&mut r, 125, Some(Key::Down), false, false, false);
    assert_eq!(r.selected(0), Some(2));
    let moved = snapshot(&mut r, &gpu, &app, out, "03-open-last", size)?;
    assert!(changed(&first, &moved, first_rect, size, 640, 360) > 500);
    assert!(changed(&first, &moved, last_rect, size, 640, 360) > 500);
    assert_eq!(changed(&first, &moved, disabled_rect, size, 640, 360), 0);
    assert_eq!(
        key(&mut r, 36, Some(Key::Enter), true, false, false).1,
        Some(Action {
            mount: 0,
            owner: None,
            index: 2
        })
    );
    key(&mut r, 36, Some(Key::Enter), false, false, false);
    assert!(r.focus_is_trigger(0) && !r.overlay_open());
    let confirmed = snapshot(&mut r, &gpu, &app, out, "04-confirmed-focus", size)?;
    assert!(changed(&moved, &confirmed, last_rect, size, 640, 360) > 500);
    let trigger_ring = r
        .trigger_rect(0)
        .unwrap()
        .expand_to_min_size(Size::new(224.0, 56.0));
    assert!(
        changed(&closed, &confirmed, trigger_ring, size, 640, 360) > 100,
        "focus restoration must paint the trigger ring"
    );
    // Flip and clamp through shared anchored placement, then fresh hit regions.
    key(&mut r, 36, Some(Key::Enter), true, false, false);
    key(&mut r, 36, Some(Key::Enter), false, false, false);
    snapshot(
        &mut r,
        &gpu,
        &app,
        out,
        "05-flipped",
        Size::new(560.0, 280.0),
    )?;
    let panel = r.panel_rect(0);
    assert!(panel.origin.y < r.trigger_rect(0).unwrap().origin.y);
    assert!(panel.origin.x >= 0.0 && panel.origin.y >= 0.0);
    r.set_visible(0, false);
    assert!(!r.overlay_open());
    snapshot(&mut r, &gpu, &app, out, "06-unmounted", size)?;
    submenu_pixels(&gpu, &app, out, size)?;

    #[cfg(target_os = "macos")]
    let mut native_windows = 0;
    #[cfg(not(target_os = "macos"))]
    let native_windows = 0;
    #[cfg(target_os = "macos")]
    appkit::run_with_input(false, |window| {
        native_focus_regressions(window, size);
        native_submenu(window, size);
        let mut r = Recipe::default();
        // The native object's window number is validated before dispatch.
        assert!(window
            .key_input(36, 10, false, 0, window.number() + 1)
            .is_none());
        assert!(window
            .pointer_input(
                appkit::Point { x: 20.0, y: 20.0 },
                1,
                0,
                window.number() + 1
            )
            .is_none());
        native_key(&mut r, window, 48, 10, false, 0);
        native_key(&mut r, window, 48, 11, false, 0);
        native_key(&mut r, window, 36, 10, false, 0);
        assert_eq!(native_key(&mut r, window, 36, 10, true, 0), (true, None));
        native_key(&mut r, window, 36, 11, false, 0);
        r.scene(size);
        assert!(r.is_open(0));
        let disabled = r.row_rect(0, 1).unwrap().center();
        assert_eq!(native_click(&mut r, window, disabled), None);
        assert!(r.is_open(0));
        native_key(&mut r, window, 125, 10, false, 0);
        native_key(&mut r, window, 125, 11, false, 0);
        assert_eq!(r.selected(0), Some(2));
        snapshot(
            &mut r,
            &gpu,
            &app,
            out,
            &format!("07-native-window-{native_windows}"),
            size,
        )
        .unwrap();
        assert_eq!(
            native_key(&mut r, window, 49, 10, false, 0).1,
            Some(Action {
                mount: 0,
                owner: None,
                index: 2
            })
        );
        native_key(&mut r, window, 49, 11, false, 0);
        assert!(r.focus_is_trigger(0));
        r.scene(size);
        let trigger = r.trigger_rect(0).unwrap().center();
        native_click(&mut r, window, trigger);
        r.scene(size);
        let row = r.row_rect(0, 0).unwrap().center();
        assert_eq!(
            native_click(&mut r, window, row),
            Some(Action {
                mount: 0,
                owner: None,
                index: 0
            })
        );
        r.scene(size);
        native_click(&mut r, window, trigger);
        native_key(&mut r, window, 53, 10, false, 0);
        native_key(&mut r, window, 53, 11, false, 0);
        assert!(!r.overlay_open() && r.focus_is_trigger(0));
        r.scene(size);
        native_click(&mut r, window, trigger);
        r.scene(size);
        let b = r.trigger_rect(1).unwrap().center();
        native_click(&mut r, window, b); // dismiss, no cross-mount click-through
        assert!(!r.is_open(0) && !r.is_open(1));
        r.scene(size);
        native_click(&mut r, window, b);
        assert!(r.is_open(1));
        r.focus_lost(); // Explicit lifecycle call, not a native focus event.
        assert!(!r.overlay_open() && !r.gesture_owned());
        r.set_visible(0, false);
        r.set_visible(1, false);
        assert_eq!(native_key(&mut r, window, 36, 11, false, 0).1, None);
        native_windows += 1;
    });
    fs::write(
        out.join("evidence.json"),
        serde_json::to_vec_pretty(&serde_json::json!({
            "adapter": format!("{:?}", gpu.adapter_info()), "slug_text_and_chrome": cfg!(feature = "slug"),
            "pixels": "real adapter readback; root and child open/close, highlight, disabled row and flipped root placement checked",
            "native_input": if cfg!(target_os = "macos") { "owned AppKit NSEvent objects decoded into the same recipe; no hardware input or global event posting" } else { "AppKit checks unavailable on this platform" },
            "native_windows": native_windows, "focus_loss": "explicit lifecycle call", "result": "passed",
            "focus_regressions": "arrow then Tab exits to B; missing unfocused Enter/Space release allows a fresh press while repeats remain suppressed",
            "composition": "no composition target; physical input and IME composition not established"
        }))?,
    )?;
    println!("Dropdown acceptance passed: {}", out.display());
    Ok(())
}
