//! Actual NSView/NSWindow geometry and same-scene Metal frame proof.
use super::*;
use mikui_graphics::walker::frames::FrameError;
use mikui_runtime::TextVariant;

unsafe extern "C" fn flipped(_: Id, _: Sel) -> Bool {
    boolean(true)
}
fn flipped_class() -> Id {
    static CLASS: OnceLock<usize> = OnceLock::new();
    *CLASS.get_or_init(|| unsafe {
        let c = objc_allocateClassPair(class(c"NSView"), c"Mikui605FrameView".as_ptr(), 0);
        assert!(!c.is_null());
        #[cfg(target_arch = "aarch64")]
        let encoding = c"B16@0:8";
        #[cfg(target_arch = "x86_64")]
        let encoding = c"c16@0:8";
        assert_ne!(
            class_addMethod(
                c,
                sel_registerName(c"isFlipped".as_ptr()),
                flipped as *const _,
                encoding.as_ptr()
            ),
            boolean(false)
        );
        objc_registerClassPair(c);
        c as usize
    }) as Id
}
fn close_rect(actual: Rect, expected: Rect) {
    for (a, b) in [
        (actual.origin.x, expected.origin.x),
        (actual.origin.y, expected.origin.y),
        (actual.size.width, expected.size.width),
        (actual.size.height, expected.size.height),
    ] {
        assert!((a - b).abs() < 0.001, "{actual:?} != {expected:?}");
    }
}
// All frame-sensitive dispatches in this probe revalidate the owned view before
// reaching #791's owner/tree/session/generation checks. Retire on failure.
fn drain_frame(owner: &Rc<RefCell<Owner>>, attachment: &mut Attachment<'_>) -> Option<Verdict> {
    if attachment.frame_generation != Some(attachment.shared.lock().unwrap().generation)
        || attachment
            .stamp
            .and_then(|s| s.validate(&attachment.host).ok())
            .is_none()
    {
        attachment.shared.lock().unwrap().fence();
        attachment.retire();
    }
    drain(owner, &attachment.shared)
}

pub(super) fn run(main: &Main) {
    let _pool = Pool::new(main);
    for is_flipped in [false, true] {
        let count = Rc::new(Cell::new(0));
        let mut fixture = Owner::new(605, count.clone());
        let mut tree = AppTree::new();
        let scroll = tree.push_scroll_area(tree.root(), "w-64 h-32").unwrap();
        tree.push_text(scroll, "spacer", TextVariant::Body, "h-8")
            .unwrap();
        let counter = count.clone();
        let action = tree
            .actions_mut()
            .register_local(move |_| counter.set(counter.get() + 1));
        let source = tree
            .push_button(
                scroll,
                "frame",
                ButtonVariant::Primary,
                "w-40 h-16",
                Some(action),
            )
            .unwrap();
        for row in 0..24 {
            tree.push_text(scroll, format!("tail {row}"), TextVariant::Body, "py-2")
                .unwrap();
        }
        tree.set_scale(tree.root(), 0.9);
        tree.set_scale(scroll, 0.8);
        tree.set_scale(source, 1.5);
        fixture.replace_tree(Rc::new(RefCell::new(tree)), source);
        fixture.offsets.insert(scroll, 20.0);
        let owner = Rc::new(RefCell::new(fixture));
        let shared = owner.borrow().shared.clone();
        let mut attachment = Attachment::new(main, shared.clone());
        // A child view deliberately differs from the content view in origin,
        // frame size, bounds origin and bounds size. The window stays hidden.
        let parent = attachment.host.view.retained(main);
        let child = unsafe {
            let allocated: Id = send0(
                if is_flipped {
                    flipped_class()
                } else {
                    class(c"NSView")
                },
                c"alloc",
            );
            let child = Owned::take(
                send1(
                    allocated,
                    c"initWithFrame:",
                    Rect {
                        origin: Point { x: 30.0, y: 25.0 },
                        size: Size {
                            width: 320.0,
                            height: 192.0,
                        },
                    },
                ),
                main,
            );
            send1::<_, ()>(parent.0, c"addSubview:", child.0);
            child
        };
        attachment.host.view = child;
        for ui_scale in [1.0, 2.0] {
            attachment.ui_scale = ui_scale;
            unsafe {
                send1::<_, ()>(
                    attachment.host.view.0,
                    c"setBounds:",
                    Rect {
                        origin: Point { x: 7.0, y: 11.0 },
                        size: Size {
                            width: 400.0 / ui_scale,
                            height: 240.0 / ui_scale,
                        },
                    },
                );
            }
            publish(&owner, &mut attachment);
            let rendered = owner
                .borrow()
                .walk
                .as_ref()
                .unwrap()
                .frames
                .get(source)
                .unwrap();
            let expected = unsafe {
                screen_rect(
                    attachment.host.window.0,
                    Rect {
                        origin: Point {
                            x: 30.0 + f64::from(rendered.origin.x) * 0.8,
                            y: 25.0 + 192.0 - f64::from(rendered.height_end()) * 0.8,
                        },
                        size: Size {
                            width: f64::from(rendered.size.width) * 0.8,
                            height: f64::from(rendered.size.height) * 0.8,
                        },
                    },
                )
            };
            let object = attachment.element.as_ref().unwrap().0;
            close_rect(unsafe { frame(object) }, expected);
            let stamp = attachment.stamp.unwrap();
            assert_eq!(
                stamp.screen(&attachment.host, rendered, UiSize::new(400.0, 240.0), 0.0),
                Err(geometry::Error::InvalidScale)
            );
            assert_eq!(
                stamp.screen(
                    &attachment.host,
                    rendered,
                    UiSize::new(400.0, 240.0),
                    ui_scale * 3.0
                ),
                Err(geometry::Error::InvalidScale)
            );
            assert!(unsafe { perform(object) });
            assert_eq!(drain_frame(&owner, &mut attachment), Some(Verdict::Applied));
            #[cfg(feature = "offscreen")]
            if std::env::var_os("MIKUI_A11Y_HOST_CAPTURE_DIR").is_some() {
                pixels(
                    &owner.borrow(),
                    rendered,
                    is_flipped,
                    ui_scale,
                    stamp.backing_size(),
                );
            }
            // Move the real window without republishing the owner. Its queued
            // old frame is rejected and the retained native frame is cleared.
            let retained = attachment.element.as_ref().unwrap().retained(main);
            assert!(unsafe { perform(retained.0) });
            unsafe {
                send1::<_, ()>(
                    attachment.host.window.0,
                    c"setFrameOrigin:",
                    Point {
                        x: 160.0 + ui_scale * 10.0,
                        y: 150.0,
                    },
                );
            }
            assert_eq!(
                stamp.validate(&attachment.host),
                Err(geometry::Error::StaleFrame)
            );
            assert_eq!(drain_frame(&owner, &mut attachment), None);
            assert_eq!(shared.lock().unwrap().ack.unwrap().1, Verdict::Rejected);
            assert_eq!(unsafe { frame(retained.0) }, Rect::default());
            assert!(!unsafe { perform(retained.0) });
        }
        assert_eq!(count.get(), 2);
        publish(&owner, &mut attachment);
        let same_object = attachment.element.as_ref().unwrap().0;
        publish(&owner, &mut attachment);
        assert_eq!(attachment.element.as_ref().unwrap().0, same_object);
        let retained_generation = attachment.element.as_ref().unwrap().retained(main);
        // A fresh owner publication without native geometry publication must
        // fence the old attached frame, even when IDs/geometry coincide.
        owner.borrow_mut().publish();
        assert!(unsafe { perform(retained_generation.0) });
        assert_eq!(drain_frame(&owner, &mut attachment), None);
        assert_eq!(unsafe { frame(retained_generation.0) }, Rect::default());
        publish(&owner, &mut attachment);
        let resize_stamp = attachment.stamp.unwrap();
        unsafe {
            send1::<_, ()>(
                attachment.host.view.0,
                c"setBounds:",
                Rect {
                    origin: Point { x: 7.0, y: 11.0 },
                    size: Size {
                        width: 100.0,
                        height: 60.0,
                    },
                },
            );
        }
        assert_eq!(
            resize_stamp.validate(&attachment.host),
            Err(geometry::Error::StaleFrame)
        );
        unsafe {
            send1::<_, ()>(
                attachment.host.view.0,
                c"setBounds:",
                Rect {
                    origin: Point { x: 7.0, y: 11.0 },
                    size: Size {
                        width: 200.0,
                        height: 120.0,
                    },
                },
            );
        }
        publish(&owner, &mut attachment);
        println!(
            "macos_a11y_frames: actual native geometry {:?}",
            attachment.stamp.unwrap()
        );
        let stamp = attachment.stamp.unwrap();
        unsafe {
            send1::<_, ()>(attachment.host.view.0, c"setFrameRotation:", 15.0_f64);
        }
        assert_eq!(
            stamp.validate(&attachment.host),
            Err(geometry::Error::UnsupportedViewTransform)
        );
        unsafe {
            send1::<_, ()>(attachment.host.view.0, c"setFrameRotation:", 0.0_f64);
        }
        unsafe {
            send1::<_, ()>(attachment.host.view.0, c"setHidden:", boolean(true));
        }
        assert_eq!(
            stamp.validate(&attachment.host),
            Err(geometry::Error::HiddenView)
        );
        unsafe {
            send1::<_, ()>(attachment.host.view.0, c"setHidden:", boolean(false));
        }
        publish(&owner, &mut attachment);
        let retained = attachment.element.as_ref().unwrap().retained(main);
        assert!(unsafe { perform(retained.0) });
        unsafe {
            send0::<()>(attachment.host.view.0, c"removeFromSuperview");
        }
        assert_eq!(
            attachment.stamp.unwrap().validate(&attachment.host),
            Err(geometry::Error::Detached)
        );
        assert_eq!(drain_frame(&owner, &mut attachment), None);
        assert_eq!(shared.lock().unwrap().ack.unwrap().1, Verdict::Rejected);
        assert_eq!(unsafe { frame(retained.0) }, Rect::default());
        unsafe {
            send1::<_, ()>(parent.0, c"addSubview:", attachment.host.view.0);
        }
        // Each unsupported/absent geometry retires native attachment and routes.
        for phase in 0..4 {
            {
                let mut o = owner.borrow_mut();
                let handle = o.tree.clone();
                let mut t = handle.borrow_mut();
                t.set_rotation(scroll, 0.0);
                t.set_scale(source, 1.5);
                o.offsets.insert(scroll, 20.0);
                match phase {
                    0 => {
                        o.offsets.insert(scroll, 10_000.0);
                    }
                    1 => {
                        t.set_rotation(scroll, 0.25);
                    }
                    2 => {
                        t.set_scale(source, 0.0);
                    }
                    _ => {
                        t.set_class(source, "hidden").unwrap();
                    }
                }
            }
            publish(&owner, &mut attachment);
            let error = owner
                .borrow()
                .walk
                .as_ref()
                .unwrap()
                .frames
                .get(source)
                .unwrap_err();
            assert_eq!(
                error,
                match phase {
                    0 | 2 => FrameError::FullyClipped,
                    1 => FrameError::UnsupportedRotation,
                    _ => FrameError::MissingLayout,
                }
            );
            assert!(attachment.element.is_none());
            assert!(!unsafe { perform(retained.0) });
            let target = owner
                .borrow()
                .shared
                .lock()
                .unwrap()
                .snapshot
                .as_ref()
                .unwrap()
                .iter()
                .find(|n| n.source == Some(source))
                .map(|n| n.id);
            if let Some(target) = target {
                assert!(shared
                    .lock()
                    .unwrap()
                    .submit(target, NativeAction::Press)
                    .is_none());
            }
        }
        owner.borrow_mut().close();
        attachment.retire();
        assert_eq!(count.get(), 2);
    }
    println!("macos_a11y_frames: flipped/unflipped child views, nonzero origins, UI scales 1/2, actual backing scale, window movement, detached/hidden/rotated views, clipped/hidden/unsupported nodes and stale-frame retirement passed");
}

#[cfg(feature = "offscreen")]
fn pixels(owner: &Owner, rect: UiRect, flipped: bool, ui_scale: f64, native_size: (u32, u32)) {
    use mikui_graphics::render::{capture::capture_scene_rgba, offscreen::OffscreenRenderer};
    for (width, height) in [(400, 240), (800, 480), native_size] {
        let factor = width as f32 / 400.0;
        assert!((factor - height as f32 / 240.0).abs() < 0.001);
        let gpu = OffscreenRenderer::with_backends(wgpu::Backends::METAL, width, height).unwrap();
        assert_eq!(gpu.adapter_info().backend, wgpu::Backend::Metal);
        let pixels = capture_scene_rgba(
            &gpu,
            &owner.output.as_ref().unwrap().scene,
            &owner.text,
            None,
        )
        .unwrap();
        let sample = |x: f32, y: f32| {
            let index = (((y * factor) as u32 * width + (x * factor) as u32) * 4) as usize;
            &pixels[index..index + 4]
        };
        let x = rect.center().x;
        let fill = sample(x, rect.height_end() - 6.0);
        assert_eq!(fill[3], 255);
        assert_ne!(
            fill,
            sample(399.0, 239.0),
            "paint must occupy the projected rectangle"
        );
        assert_eq!(
            fill,
            sample(x, rect.origin.y + 4.0),
            "visible fill starts at the scroll clip"
        );
        assert_ne!(
            fill,
            sample(x, rect.height_end() + 4.0),
            "fill ends at the transformed widget edge"
        );
        let dir =
            std::path::PathBuf::from(std::env::var_os("MIKUI_A11Y_HOST_CAPTURE_DIR").unwrap());
        std::fs::create_dir_all(&dir).unwrap();
        let file = std::fs::File::create(dir.join(format!(
            "frame-flipped-{flipped}-ui-{ui_scale}-pixels-{width}x{height}.png"
        )))
        .unwrap();
        let mut encoder = png::Encoder::new(file, width, height);
        encoder.set_color(png::ColorType::Rgba);
        encoder.set_depth(png::BitDepth::Eight);
        encoder
            .write_header()
            .unwrap()
            .write_image_data(&pixels)
            .unwrap();
        println!("macos_a11y_frames: {:?} Metal readback {width}x{height}, {rect:?}, ui_scale={ui_scale}, flipped={flipped}", gpu.adapter_info().name);
    }
}
