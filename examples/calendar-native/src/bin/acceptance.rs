//! Explicit adapter/readback proof of the registered native recipe. Input is
//! driven through the same host methods as winit, not injected OS events.
use mikui_core::headless::{CalendarDate, CalendarRange, HeadlessComponent};
use mikui_graphics::{capture_scene_rgba, components::CalendarControl, OffscreenRenderer};
use std::{fs, path::Path};

fn main() -> Result<(), Box<dyn std::error::Error>> {
    let out = Path::new(if cfg!(feature = "slug") {
        "target/calendar-native-acceptance/slug"
    } else {
        "target/calendar-native-acceptance/triangles"
    });
    fs::create_dir_all(out)?;
    let backend = if cfg!(target_os = "macos") {
        wgpu::Backends::METAL
    } else {
        wgpu::Backends::VULKAN
    };
    let gpu = OffscreenRenderer::with_backends(backend, 1280, 720)?;
    if cfg!(target_os = "macos") {
        assert_eq!(gpu.adapter_info().backend, wgpu::Backend::Metal);
    }
    let (mut app, r) = calendar_native::app();
    let mut evidence = Vec::new();
    let mut snapshot = |app: &mut mikui_graphics::WgpuApp,
                        name: &str|
     -> Result<Vec<u8>, Box<dyn std::error::Error>> {
        app.rebuild_scene_from_tree();
        r.borrow_mut().sync_mount(app);
        // #1197: the default app lays out and paints on Lato under `slug`.
        #[cfg(feature = "slug")]
        let font = app.slug_font_id();
        #[cfg(not(feature = "slug"))]
        let font = None;
        let pixels = capture_scene_rgba(&gpu, app.scene(), app.text_system().as_ref(), font)?;
        assert!(pixels.iter().any(|channel| *channel != 255));
        let mut encoder = png::Encoder::new(
            fs::File::create(out.join(format!("{name}.png")))?,
            1280,
            720,
        );
        encoder.set_color(png::ColorType::Rgba);
        encoder.set_depth(png::BitDepth::Eight);
        encoder.write_header()?.write_image_data(&pixels)?;
        let r = r.borrow();
        let state = r.model.state();
        evidence.push(serde_json::json!({"step":name,"active":state.active.to_string(),"selected":state.selected.map(|d| d.to_string()),"focus":format!("{:?}",r.focus)}));
        Ok(pixels)
    };
    r.borrow_mut().set_focus(Some(CalendarControl::Day));
    let january = snapshot(&mut app, "01-january")?;
    assert!(r.borrow_mut().key_down("ArrowRight", false, false, false));
    let february = snapshot(&mut app, "02-february-focus")?;
    let d = |m, day| CalendarDate::new(2024, m, day).unwrap();
    assert_eq!(r.borrow().model.state().active, d(2, 1));
    assert_ne!(january, february, "actual month pixels change");
    r.borrow_mut().key_down("ArrowDown", false, false, false);
    snapshot(&mut app, "03-week")?;
    r.borrow_mut().key_down("Enter", false, false, false);
    r.borrow_mut().key_down("Enter", false, false, true);
    r.borrow_mut().key_up("Enter");
    snapshot(&mut app, "04-selected")?;
    assert_eq!(r.borrow().model.selected(), Some(d(2, 8)));
    let day = r
        .borrow()
        .regions()
        .unwrap()
        .days
        .iter()
        .find(|day| day.date == d(2, 29))
        .unwrap()
        .button
        .visual_rect
        .center();
    r.borrow_mut().pointer_down(day);
    r.borrow_mut().pointer_up(day);
    snapshot(&mut app, "05-pointer-leap-day")?;
    assert_eq!(r.borrow().model.selected(), Some(d(2, 29)));
    r.borrow_mut().key_down("PageDown", false, false, false);
    snapshot(&mut app, "06-range-end")?;
    assert_eq!(r.borrow().model.state().active, d(3, 3));
    assert!(r.borrow().regions().unwrap().next.hit_rect.is_none());
    r.borrow_mut().model.set_disabled(true);
    snapshot(&mut app, "07-disabled")?;
    assert!(!r.borrow_mut().key_down("ArrowLeft", false, false, false));
    assert!(r
        .borrow()
        .regions()
        .unwrap()
        .days
        .iter()
        .all(|day| day.button.hit_rect.is_none()));
    r.borrow_mut()
        .model
        .set_range(CalendarRange::new(d(2, 20), d(2, 22)).unwrap());
    snapshot(&mut app, "08-range-repair")?;
    assert_eq!(r.borrow().model.selected(), None);
    assert_eq!(r.borrow().model.state().active, d(2, 22));
    fs::write(
        out.join("report.json"),
        serde_json::to_vec_pretty(
            &serde_json::json!({"adapter":format!("{:?}",gpu.adapter_info()),"checks":"PASS","steps":evidence}),
        )?,
    )?;
    println!(
        "PASS: {:?}; registered Calendar, host input, pixel readback, selection and range repair",
        gpu.adapter_info()
    );
    Ok(())
}
