//! Real GPU readback plus the normal recipe's host adapter, without OS input
//! injection. Run explicitly with `--features acceptance`; never silently skip.
use std::{cell::RefCell, fs, path::Path, rc::Rc};

use carousel_native::{Recipe, Target};
use mikui_graphics::{
    capture_scene_rgba, components::CarouselControl, OffscreenRenderer, Point, WgpuApp,
};

fn snapshot(
    app: &mut WgpuApp,
    recipe: &Rc<RefCell<Recipe>>,
    gpu: &OffscreenRenderer,
    out: &Path,
    name: &str,
    evidence: &mut Vec<serde_json::Value>,
) -> Result<Vec<u8>, Box<dyn std::error::Error>> {
    app.rebuild_scene_from_tree();
    recipe.borrow_mut().sync_mount(app);
    // #1197: the default app lays out and paints on Lato under `slug`.
    #[cfg(feature = "slug")]
    let font = app.slug_font_id();
    #[cfg(not(feature = "slug"))]
    let font = None;
    let pixels = capture_scene_rgba(gpu, app.scene(), app.text_system().as_ref(), font)?;
    if app.scene().primitives.is_empty() {
        assert!(
            pixels.iter().all(|channel| *channel == 255),
            "unmounted scene must stay blank"
        );
    } else {
        assert!(pixels.iter().any(|channel| *channel != 255));
    }
    let file = fs::File::create(out.join(format!("{name}.png")))?;
    let (width, height) = gpu.size();
    let mut encoder = png::Encoder::new(file, width, height);
    encoder.set_color(png::ColorType::Rgba);
    encoder.set_depth(png::BitDepth::Eight);
    encoder.write_header()?.write_image_data(&pixels)?;
    let r = recipe.borrow();
    evidence.push(serde_json::json!({
        "step": name, "selected": r.models.each_ref().map(|m| m.selected()),
        "disabled": r.models[0].is_disabled(), "focus": format!("{:?}", r.focus),
        "host_actions": r.host_actions, "slide_actions": r.slide_actions,
    }));
    Ok(pixels)
}

fn click(app: &mut WgpuApp, recipe: &Rc<RefCell<Recipe>>, target: Target) {
    recipe.borrow_mut().sync_mount(app);
    let point = recipe
        .borrow()
        .target_rect(target)
        .expect("mounted control")
        .center();
    recipe.borrow_mut().pointer_down(point);
    recipe.borrow_mut().pointer_up(point);
    app.rebuild_scene_from_tree();
    recipe.borrow_mut().sync_mount(app);
}

fn main() -> Result<(), Box<dyn std::error::Error>> {
    let out = Path::new(if cfg!(feature = "slug") {
        "target/carousel-native-acceptance/slug"
    } else {
        "target/carousel-native-acceptance/triangles"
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
    println!("Actual GPU adapter: {:?}", gpu.adapter_info());
    let (mut app, recipe) = carousel_native::app();
    let mut evidence = Vec::new();
    let nav = Target::Control(0, CarouselControl::Navigation);
    recipe.borrow_mut().set_focus(Some(nav));
    let first = snapshot(&mut app, &recipe, &gpu, out, "01-first", &mut evidence)?;
    assert!(recipe
        .borrow_mut()
        .key_down("ArrowRight", false, false, false));
    let second = snapshot(&mut app, &recipe, &gpu, out, "02-next", &mut evidence)?;
    assert_eq!(recipe.borrow().models[0].selected(), Some(1));
    // The selected slide's own pixels change, independently of navigation text.
    assert!((148..170).any(|y| {
        let start = (y * 1280 + 130) * 4;
        first[start..start + 500 * 4] != second[start..start + 500 * 4]
    }));
    {
        let mut r = recipe.borrow_mut();
        assert!(!r.key_down("ArrowDown", false, false, false));
        assert!(!r.key_down("End", false, true, false));
        assert!(r.key_down("End", false, false, false));
        assert!(r.key_down("ArrowRight", false, false, false));
        assert_eq!(r.models[0].selected(), Some(2));
    }
    app.rebuild_scene_from_tree();
    let next = Target::Control(0, CarouselControl::Next);
    click(&mut app, &recipe, next);
    assert_eq!(recipe.borrow().focus, Some(next));
    assert_eq!(recipe.borrow().models[0].selected(), Some(2));
    snapshot(
        &mut app,
        &recipe,
        &gpu,
        out,
        "03-boundary-focus",
        &mut evidence,
    )?;
    {
        let mut r = recipe.borrow_mut();
        r.set_focus(Some(Target::Control(1, CarouselControl::Navigation)));
        assert!(!r.key_down("ArrowRight", false, false, false));
        assert!(r.key_down("ArrowUp", false, false, false));
        assert_eq!(r.models[1].selected(), Some(2));
        assert!(r.key_down("ArrowDown", false, false, false));
        assert_eq!(r.models[1].selected(), Some(0));
    }
    click(&mut app, &recipe, Target::Slide(0, 2));
    {
        let mut r = recipe.borrow_mut();
        assert!(!r.key_down("Home", false, false, false));
        r.key_down(" ", false, false, false);
        r.key_down(" ", false, false, true);
        r.key_up(" ");
        assert_eq!(r.slide_actions, 2); // pointer plus one keyboard activation
        r.models[0].select(0); // host selection while a descendant has focus
    }
    snapshot(
        &mut app,
        &recipe,
        &gpu,
        out,
        "04-focus-recovered",
        &mut evidence,
    )?;
    assert_eq!(recipe.borrow().focus, Some(nav));
    click(&mut app, &recipe, Target::Disable);
    click(&mut app, &recipe, Target::Control(0, CarouselControl::Next));
    assert_eq!(recipe.borrow().models[0].selected(), Some(0));
    recipe.borrow_mut().set_focus(Some(nav));
    assert!(!recipe.borrow_mut().key_down("End", false, false, false));
    snapshot(&mut app, &recipe, &gpu, out, "05-disabled", &mut evidence)?;
    click(&mut app, &recipe, Target::Empty);
    assert_eq!(recipe.borrow().models[0].selected(), None);
    assert!(!recipe
        .borrow()
        .focus_order()
        .iter()
        .any(|t| matches!(t, Target::Slide(..))));
    snapshot(
        &mut app,
        &recipe,
        &gpu,
        out,
        "06-empty-disabled",
        &mut evidence,
    )?;
    click(&mut app, &recipe, Target::After);
    {
        let mut r = recipe.borrow_mut();
        r.key_down("Enter", false, false, false);
        r.key_up("Enter");
        assert_eq!(r.host_actions, 2);
        r.key_down("Tab", true, false, false);
        assert_eq!(r.focus, Some(Target::Last));
        r.key_down("Tab", false, false, false);
        assert_eq!(r.focus, Some(Target::After));
        r.key_down("Enter", false, false, false);
        r.cancel();
        r.key_up("Enter");
        assert_eq!(r.host_actions, 2);
        r.activate(Target::Disable);
        r.activate(Target::Empty);
        r.models[0].set_slide_count(1);
        assert!(!r.models[0].can_previous() && !r.models[0].can_next());
    }
    snapshot(
        &mut app,
        &recipe,
        &gpu,
        out,
        "07-single-restored",
        &mut evidence,
    )?;
    // A structural host update removes a focused descendant and its old hit.
    recipe.borrow_mut().set_focus(Some(Target::Slide(0, 0)));
    recipe.borrow_mut().models[0].set_slide_count(0);
    app.rebuild_scene_from_tree();
    assert_eq!(recipe.borrow().focus, Some(nav));
    assert!(recipe.borrow().target_rect(Target::Slide(0, 0)).is_none());
    recipe.borrow_mut().pointer_down(Point::new(-1.0, -1.0));
    recipe.borrow_mut().pointer_up(Point::new(-1.0, -1.0));
    // Exercise mount teardown and singleton identity through the same tree,
    // renderer and host reconciliation used by the interactive window.
    let node = {
        let core = app.core().unwrap().borrow();
        core.tree().get(core.tree().root()).unwrap().children[0]
    };
    let singleton = snapshot(&mut app, &recipe, &gpu, out, "08-singleton", &mut evidence)?;
    let duplicate = {
        let mut core = app.core().unwrap().borrow_mut();
        let tree = core.tree_mut();
        tree.push_custom(
            tree.root(),
            "carousel-native-recipe",
            serde_json::json!({}),
            "h-175",
        )?
    };
    let duplicated = snapshot(&mut app, &recipe, &gpu, out, "09-duplicate", &mut evidence)?;
    assert_eq!(singleton, duplicated, "duplicate must not paint");
    let actions = recipe.borrow().host_actions;
    click(&mut app, &recipe, Target::Before);
    assert_eq!(recipe.borrow().host_actions, actions + 1);
    let after = recipe.borrow().target_rect(Target::After).unwrap().center();
    recipe.borrow_mut().pointer_down(after);
    recipe.borrow_mut().key_down("Enter", false, false, false);
    app.core()
        .unwrap()
        .borrow_mut()
        .tree_mut()
        .set_class(node, "hidden")?;
    snapshot(&mut app, &recipe, &gpu, out, "10-hidden", &mut evidence)?;
    assert!(recipe.borrow().focus.is_none());
    assert!(recipe.borrow().target_rect(Target::After).is_none());
    app.core()
        .unwrap()
        .borrow_mut()
        .tree_mut()
        .set_class(node, "h-175")?;
    snapshot(&mut app, &recipe, &gpu, out, "11-remounted", &mut evidence)?;
    recipe.borrow_mut().key_up("Enter");
    recipe.borrow_mut().pointer_up(after);
    assert_eq!(recipe.borrow().host_actions, actions + 1);
    click(&mut app, &recipe, Target::After);
    assert_eq!(recipe.borrow().host_actions, actions + 2);
    // Removal with another matching node still present must not transfer state.
    recipe.borrow_mut().key_down(" ", false, false, false);
    app.core()
        .unwrap()
        .borrow_mut()
        .tree_mut()
        .remove_node(node)
        .unwrap();
    snapshot(&mut app, &recipe, &gpu, out, "12-removed", &mut evidence)?;
    recipe.borrow_mut().key_up(" ");
    recipe.borrow_mut().pointer_down(after);
    recipe.borrow_mut().pointer_up(after);
    assert_eq!(recipe.borrow().host_actions, actions + 2);
    assert!(recipe.borrow().focus.is_none());
    assert!(recipe.borrow().focus_order().is_empty());
    assert!(app.scene().primitives.is_empty());
    app.core()
        .unwrap()
        .borrow_mut()
        .tree_mut()
        .remove_node(duplicate)
        .unwrap();

    // Use a fresh registered composition for the independent resize checks.
    let (mut app, recipe) = carousel_native::app();
    // Retina-sized surface and logical viewport; fresh geometry after resize.
    app.set_surface_size(1920, 1440, 2.0);
    app.rebuild_scene_from_tree();
    assert_eq!(app.scene().viewport.width, 960.0);
    assert!(recipe.borrow().target_rect(Target::After).is_some());
    app.set_surface_size(1000, 800, 2.0);
    app.rebuild_scene_from_tree();
    assert!(recipe.borrow().target_rect(Target::After).is_none());
    assert_eq!(recipe.borrow().focus, None);
    fs::write(
        out.join("evidence.json"),
        serde_json::to_vec_pretty(&serde_json::json!({
            "adapter": format!("{:?}", gpu.adapter_info()),
        "slug_chrome": cfg!(feature = "slug"),
            "input": "normal host adapter calls; no OS input injection", "steps": evidence,
            "mount_lifecycle_and_singleton": "passed",
            "resize_and_scale": "passed", "result": "passed"
        }))?,
    )?;
    println!(
        "Carousel native acceptance passed; evidence: {}",
        out.display()
    );
    Ok(())
}
