//! Actual Metal readback and owned AppKit NSEvent decoding at measured native
//! content sizes. No hardware input, global posting, or accessibility claim.
use date_picker_native::{Change, Recipe, VIEWPORT};
use mikui_core::headless::{CalendarDate, CalendarRange};
use mikui_graphics::{
    capture_scene_rgba, input_router::RouterKey, OffscreenRenderer, Point, Rect, Size, WgpuApp,
};
use std::{fs, path::Path};
#[cfg(target_os = "macos")]
#[allow(dead_code)]
#[path = "../../../../crates/native/examples/window_probe/appkit.rs"]
mod appkit;
fn font(app: &WgpuApp) -> Option<mikui_text::FontId> {
    #[cfg(feature = "slug")]
    {
        app.slug_font_id()
    }
    #[cfg(not(feature = "slug"))]
    {
        let _ = app;
        None
    }
}
fn d(m: u8, day: u8) -> CalendarDate {
    CalendarDate::new(2024, m, day).unwrap()
}
fn key(r: &mut Recipe, code: u16, down: bool, repeat: bool, shift: bool) -> (bool, Option<Change>) {
    let physical = match code {
        53 => RouterKey::Escape,
        48 => RouterKey::Tab,
        c => RouterKey::Other(format!("native:{c}")),
    };
    let logical = match code {
        36 => Some("Enter"),
        49 => Some(" "),
        123 => Some("ArrowLeft"),
        124 => Some("ArrowRight"),
        125 => Some("ArrowDown"),
        126 => Some("ArrowUp"),
        115 => Some("Home"),
        119 => Some("End"),
        116 => Some("PageUp"),
        121 => Some("PageDown"),
        _ => None,
    };
    r.key(physical, logical, down, repeat, shift)
}
fn tap(r: &mut Recipe, code: u16) -> Option<Change> {
    let change = key(r, code, true, false, false).1;
    key(r, code, false, false, false);
    r.scene(VIEWPORT);
    change
}
fn day(r: &Recipe, date: CalendarDate) -> Rect {
    r.regions(0)
        .unwrap()
        .days
        .iter()
        .find(|d| d.date == date)
        .unwrap()
        .button
        .visual_rect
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
    let pixels = capture_scene_rgba(gpu, &scene, app.text_system().as_ref(), font(app))?;
    assert!(pixels.chunks_exact(4).all(|p| p[3] == 255));
    let (w, h) = gpu.size();
    let mut png = png::Encoder::new(fs::File::create(out.join(format!("{name}.png")))?, w, h);
    png.set_color(png::ColorType::Rgba);
    png.set_depth(png::BitDepth::Eight);
    png.write_header()?.write_image_data(&pixels)?;
    Ok(pixels)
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
fn backend() -> wgpu::Backends {
    if cfg!(target_os = "macos") {
        wgpu::Backends::METAL
    } else {
        wgpu::Backends::VULKAN
    }
}
#[cfg(target_os = "macos")]
fn native_key(
    r: &mut Recipe,
    w: &appkit::Window<'_>,
    code: u16,
    down: bool,
    repeat: bool,
    shift: bool,
) -> Option<Change> {
    let input = w
        .key_input(
            code,
            if down { 10 } else { 11 },
            repeat,
            if shift { 1 << 17 } else { 0 },
            w.number(),
        )
        .unwrap();
    let appkit::Input::Key {
        code,
        down,
        repeat,
        modifiers,
    } = input
    else {
        panic!("key snapshot")
    };
    key(r, code, down, repeat, modifiers & (1 << 17) != 0).1
}
#[cfg(target_os = "macos")]
fn native_tap(r: &mut Recipe, w: &appkit::Window<'_>, code: u16, shift: bool) -> Option<Change> {
    let change = native_key(r, w, code, true, false, shift);
    native_key(r, w, code, false, false, shift);
    change
}
#[cfg(target_os = "macos")]
fn native_pointer(r: &mut Recipe, w: &appkit::Window<'_>, p: Point, down: bool) -> Option<Change> {
    let input = w
        .pointer_input(
            appkit::Point {
                x: p.x as f64,
                y: w.content_size().1 - p.y as f64,
            },
            if down { 1 } else { 2 },
            0,
            w.number(),
        )
        .unwrap();
    let appkit::Input::Pointer { position, down, .. } = input else {
        panic!("pointer snapshot")
    };
    let (x, y) = w.logical_position(position);
    assert!(
        (x - p.x as f64).abs() < 0.01 && (y - p.y as f64).abs() < 0.01,
        "native coordinate round trip"
    );
    r.pointer_move(Point::new(x as f32, y as f32));
    let out = r.pointer(down);
    assert!(out.0);
    out.1
}
#[cfg(target_os = "macos")]
fn native_click(r: &mut Recipe, w: &appkit::Window<'_>, p: Point) -> Option<Change> {
    native_pointer(r, w, p, true);
    native_pointer(r, w, p, false)
}
fn main() -> Result<(), Box<dyn std::error::Error>> {
    let out = std::env::args()
        .nth(1)
        .expect("pass evidence output directory");
    let out = Path::new(&out);
    fs::create_dir_all(out)?;
    let gpu =
        OffscreenRenderer::with_backends(backend(), VIEWPORT.width as u32, VIEWPORT.height as u32)?;
    if cfg!(target_os = "macos") {
        assert_eq!(gpu.adapter_info().backend, wgpu::Backend::Metal);
    }
    let mut r = Recipe::default();
    let app = date_picker_native::app(r.scene(VIEWPORT));
    let spec = mikui_text::LayoutSpec {
        font_id: font(&app).unwrap_or(mikui_text::FontId::BITMAP),
        ..Default::default()
    };
    let runs = app
        .text_system()
        .layout("2024-02-29 Clear Previous", &spec, None);
    let lane = if cfg!(feature = "slug") {
        mikui_text::TextRenderClass::Slug
    } else {
        mikui_text::TextRenderClass::Bitmap
    };
    assert!(!runs.is_empty() && runs.iter().all(|run| run.render_class == lane));
    let closed = snapshot(&mut r, &gpu, &app, out, "01-closed", VIEWPORT)?;
    tap(&mut r, 48);
    tap(&mut r, 36);
    let opened = snapshot(&mut r, &gpu, &app, out, "02-january-open", VIEWPORT)?;
    assert!(changed(&closed, &opened, r.panel_rect(0), VIEWPORT, 800, 620) > 1000);
    tap(&mut r, 124);
    assert_eq!(r.state(0).active, d(2, 1));
    let feb = snapshot(&mut r, &gpu, &app, out, "03-february", VIEWPORT)?;
    // Standalone popups are opaque: changing covered host content must not
    // bleed text or chrome through the Calendar surface.
    r.host_actions = 9876;
    let covered = snapshot(&mut r, &gpu, &app, out, "03-covered-host", VIEWPORT)?;
    assert_eq!(
        changed(&feb, &covered, r.panel_rect(0), VIEWPORT, 800, 620),
        0
    );
    r.host_actions = 0;
    let old = day(&r, d(2, 1));
    let next = day(&r, d(2, 8));
    let disabled = day(&r, d(2, 29));
    tap(&mut r, 125);
    let moved = snapshot(&mut r, &gpu, &app, out, "04-week-focus", VIEWPORT)?;
    assert!(changed(&feb, &moved, old, VIEWPORT, 800, 620) > 50);
    assert!(changed(&feb, &moved, next, VIEWPORT, 800, 620) > 50);
    assert_eq!(changed(&feb, &moved, disabled, VIEWPORT, 800, 620), 0);
    assert_eq!(
        tap(&mut r, 36),
        Some(Change {
            mount: 0,
            value: Some(d(2, 8))
        })
    );
    assert!(r.focus_is_trigger(0));
    let selected = snapshot(&mut r, &gpu, &app, out, "05-selection-dismissed", VIEWPORT)?;
    assert!(changed(&moved, &selected, r.panel_rect(0), VIEWPORT, 800, 620) > 1000);
    let ring = r
        .trigger_rect(0)
        .unwrap()
        .expand_to_min_size(Size::new(296.0, 56.0));
    assert!(changed(&closed, &selected, ring, VIEWPORT, 800, 620) > 50);
    let trigger = r.trigger_visual_rect(0).unwrap();
    let halo = Rect::new(
        Point::new(trigger.origin.x, trigger.origin.y - 5.0),
        Size::new(trigger.size.width, 4.0),
    );
    assert!(changed(&closed, &selected, halo, VIEWPORT, 800, 620) > 10);
    r.open(0);
    snapshot(&mut r, &gpu, &app, out, "06-selected-reopen", VIEWPORT)?;
    let clear = r.clear_rect(0).unwrap().center();
    r.pointer_move(clear);
    r.pointer(true);
    assert_eq!(
        r.pointer(false).1,
        Some(Change {
            mount: 0,
            value: None
        })
    );
    snapshot(&mut r, &gpu, &app, out, "07-cleared", VIEWPORT)?;
    r.open(0);
    let bounded = CalendarRange::new(d(2, 10), d(2, 20)).unwrap();
    r.set_range(0, bounded);
    snapshot(&mut r, &gpu, &app, out, "08-disabled-bounds", VIEWPORT)?;
    let disabled = day(&r, d(2, 9));
    let before = snapshot(
        &mut r,
        &gpu,
        &app,
        out,
        "09-before-disabled-press",
        VIEWPORT,
    )?;
    r.pointer_move(disabled.center());
    r.pointer(true);
    assert_eq!(r.pointer(false).1, None);
    let after = snapshot(&mut r, &gpu, &app, out, "10-after-disabled-press", VIEWPORT)?;
    assert_eq!(changed(&before, &after, disabled, VIEWPORT, 800, 620), 0);
    assert!(r.is_open(0) && r.state(0).selected.is_none());
    r.set_disabled(0, true);
    snapshot(&mut r, &gpu, &app, out, "11-disabled-owner", VIEWPORT)?;
    #[cfg(target_os = "macos")]
    let mut native_evidence = Vec::new();
    #[cfg(not(target_os = "macos"))]
    let native_evidence: Vec<serde_json::Value> = Vec::new();
    #[cfg(target_os = "macos")]
    appkit::run_with_input(false, |w| {
        let window_index = native_evidence.len();
        assert!(w.key_input(36, 10, false, 0, w.number() + 1).is_none());
        assert!(w
            .pointer_input(appkit::Point { x: 20.0, y: 20.0 }, 1, 0, w.number() + 1)
            .is_none());
        let mut sizes = Vec::new();
        for (index, (width, height)) in [(800.0, 620.0), (920.0, 700.0), (760.0, 560.0)]
            .into_iter()
            .enumerate()
        {
            let measured = w.set_content_size(width, height);
            assert_eq!(measured, (width, height));
            let size = Size::new(measured.0 as f32, measured.1 as f32);
            let scale = w.scale();
            let pw = (width * scale).round() as u32;
            let ph = (height * scale).round() as u32;
            let gpu = OffscreenRenderer::with_backends(backend(), pw, ph).unwrap();
            assert_eq!(gpu.adapter_info().backend, wgpu::Backend::Metal);
            let mut r = Recipe::default();
            r.scene(size);
            native_tap(&mut r, w, 48, false);
            native_key(&mut r, w, 36, true, false, false);
            native_key(&mut r, w, 36, true, true, false);
            native_key(&mut r, w, 36, false, false, false);
            assert!(r.is_open(0) && r.state(0).selected.is_none());
            r.scene(size);
            let disabled = day(&r, d(1, 14)).center();
            assert_eq!(native_click(&mut r, w, disabled), None);
            assert!(r.is_open(0));
            native_tap(&mut r, w, 124, false);
            r.scene(size);
            assert_eq!(r.state(0).active, d(2, 1));
            // Shift+Tab reaches Previous, forward Tab returns to the one day.
            native_tap(&mut r, w, 48, true);
            native_tap(&mut r, w, 48, false);
            assert!(r.state(0).focused);
            snapshot(
                &mut r,
                &gpu,
                &app,
                out,
                &format!("native-{window_index}-{index}-focus"),
                size,
            )
            .unwrap();
            assert_eq!(
                native_tap(&mut r, w, 49, false),
                Some(Change {
                    mount: 0,
                    value: Some(d(2, 1))
                })
            );
            r.scene(size);
            assert!(r.focus_is_trigger(0));
            let trigger = r.trigger_rect(0).unwrap().center();
            native_click(&mut r, w, trigger);
            r.scene(size);
            let leap = day(&r, d(2, 29)).center();
            assert_eq!(
                native_click(&mut r, w, leap),
                Some(Change {
                    mount: 0,
                    value: Some(d(2, 29))
                })
            );
            r.scene(size);
            native_click(&mut r, w, trigger);
            r.scene(size);
            let clear = r.clear_rect(0).unwrap().center();
            assert_eq!(
                native_click(&mut r, w, clear),
                Some(Change {
                    mount: 0,
                    value: None
                })
            );
            r.scene(size);
            native_click(&mut r, w, trigger);
            r.scene(size);
            native_tap(&mut r, w, 53, false);
            assert!(!r.is_open(0));
            r.scene(size);
            native_click(&mut r, w, trigger);
            r.scene(size);
            let other = r.trigger_rect(1).unwrap().center();
            native_click(&mut r, w, other);
            assert!(!r.is_open(0) && !r.is_open(1));
            r.scene(size);
            native_click(&mut r, w, other);
            assert!(r.is_open(1));
            r.focus_lost();
            assert!(!r.is_open(1) && !r.gesture_owned());
            r.scene(size);
            // No release after blur. Repeats cannot reopen; a fresh key can.
            native_tap(&mut r, w, 48, false);
            native_key(&mut r, w, 36, true, false, false);
            assert!(r.is_open(0));
            r.focus_lost();
            native_tap(&mut r, w, 48, false);
            native_key(&mut r, w, 36, true, true, false);
            assert!(!r.is_open(0));
            native_key(&mut r, w, 36, true, false, false);
            assert!(r.is_open(0));
            native_key(&mut r, w, 36, false, false, false);
            r.scene(size);
            // Resize the *actual* window with a day press outstanding.
            let p = day(&r, d(2, 20)).center();
            native_pointer(&mut r, w, p, true);
            let resized = w.set_content_size(width + 20.0, height + 20.0);
            r.scene(Size::new(resized.0 as f32, resized.1 as f32));
            assert!(r.gesture_owned());
            assert_eq!(native_pointer(&mut r, w, p, false), None);
            assert!(!r.gesture_owned());
            let restored = w.set_content_size(width, height);
            assert_eq!(restored, measured);
            r.scene(size);
            snapshot(
                &mut r,
                &gpu,
                &app,
                out,
                &format!("native-{window_index}-{index}-resized"),
                size,
            )
            .unwrap();
            r.set_visible(0, false);
            r.set_visible(1, false);
            native_key(&mut r, w, 36, false, false, false);
            assert!(!r.is_open(0) && !r.is_open(1));
            sizes.push(serde_json::json!({"logical":[width,height],"scale":scale,"physical":[pw,ph],"resize":resized,"input":"owned NSEvent; measured content coordinates"}));
        }
        native_evidence.push(serde_json::json!({"window":window_index,"sizes":sizes}));
    });
    fs::write(
        out.join("evidence.json"),
        serde_json::to_vec_pretty(&serde_json::json!({
            "result":"passed","adapter":format!("{:?}",gpu.adapter_info()),"text_lane":format!("{lane:?}"),
            "native_windows":native_evidence,"pixel_checks":"popup appearance/removal, old/new day focus, stable disabled pixels, trigger focus, opaque output",
            "input_scope":"owned AppKit NSEvent objects; explicit focus-loss lifecycle calls; no physical keyboard or AT acceptance"
        }))?,
    )?;
    println!(
        "PASS: {:?}; {lane:?}; {} owned native windows",
        gpu.adapter_info(),
        native_evidence.len()
    );
    Ok(())
}
